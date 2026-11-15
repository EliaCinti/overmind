//! Agent execution: atomic task checkout, isolated git worktrees, process
//! supervision with timeouts, session resume, output capture and cost
//! recording.
//!
//! Design follows Paperclip's session model (`agent_task_sessions`,
//! `cost_events`) and Vibe Kanban's worktree-per-run isolation
//! (ADR-0008, ADR-0009).

use std::path::{Path, PathBuf};
use std::process::Stdio;

use serde_json::{Value, json};
use tokio::process::Command;

use crate::audit;
use crate::db::AppState;
use crate::domain::{ExecutionKind, event_kind};
use crate::files;
use crate::governance;

/// How a working agent asks for a meeting: a control file in its working
/// directory (ADR-0020). A file, not stdout, because the last JSON line of a
/// run belongs to the adapter's own result envelope.
const MEETING_REQUEST_FILE: &str = "MEETING_REQUEST.json";

/// Where files you attached to a task are placed, inside the run directory
/// (M17). A named directory rather than the root for two reasons: in a `code`
/// run the root is a git worktree and loose files would land in the diff, and
/// in either kind the output collector must be able to tell what the agent
/// *produced* from what it was *given*.
const INPUTS_DIR: &str = "inputs";

/// Where a `code` run puts anything that is not a code change — a report, a
/// chart, a generated file. Git-excluded, collected as artifacts. A knowledge
/// run needs no such convention: everything it writes is the deliverable.
const DELIVERABLES_DIR: &str = "deliverables";

/// A cap on how many files one run can hand back. Not a policy about what is
/// reasonable — a guard so a runaway loop writing files cannot fill the
/// database.
const MAX_ARTIFACTS: usize = 200;

/// Text kept inline in the row for preview and search; beyond this only the
/// file on disk. 256 KB is far past any document a human reads in a drawer.
const MAX_INLINE_BYTES: u64 = 256 * 1024;
/// What a run stopped short writes for the next attempt (ADR-0050 §4) --
/// under `deliverables/` in a code run, so it never lands in the diff.
const HANDOFF_FILE: &str = "HANDOFF.md";
/// How much of a run's own handoff, and of its last words, a handoff keeps.
const MAX_HANDOFF_CHARS: usize = 16_000;
/// How much of a meeting request is read. Far above any request -- the server
/// shortens a long reason itself (`clamp_agent_text`) -- and still a ceiling,
/// so a device planted under the name cannot be read without end.
const MAX_MEETING_REQUEST_CHARS: usize = 256_000;
const HANDOFF_TAIL_CHARS: usize = 2_000;

/// Files attached to this task, as `(filename, mime, size, absolute path)`.
async fn task_inputs(state: &AppState, task_id: &str) -> Vec<(String, String, i64, String)> {
    // The task's own files, plus the files of the thread it was born in
    // (ADR-0038): the CEO's description says "read the sketch", so the
    // sketch has to be there. Only posted files (message_id set) ride —
    // a staged upload nobody sent is nobody's input.
    sqlx::query_as(
        "SELECT filename, mime, size_bytes, path FROM attachments
         WHERE task_id = ?1
            OR (message_id IS NOT NULL AND conversation_id IS NOT NULL
                AND conversation_id = (SELECT conversation_id FROM tasks WHERE id = ?1))
         ORDER BY created_at",
    )
    .bind(task_id)
    .fetch_all(&state.pool)
    .await
    .unwrap_or_default()
}

/// Copy the task's attachments into the run directory before the agent starts.
///
/// Best-effort: a file that cannot be copied costs the agent that input, and
/// the prompt still names it — better than failing a run over one unreadable
/// upload. The agent is told what is there and where.
async fn place_inputs(ctx: &SessionContext) {
    let inputs = task_inputs(&ctx.state, &ctx.task_id).await;
    if inputs.is_empty() {
        return;
    }
    let dir = ctx.worktree_dir.join(INPUTS_DIR);
    if tokio::fs::create_dir_all(&dir).await.is_err() {
        return;
    }
    for (name, _, _, path) in &inputs {
        let _ = tokio::fs::copy(path, dir.join(files::safe_name(name))).await;
    }
}

/// Who the agent is, compiled for the prompt (ADR-0005 / M14).
///
/// The characterization is structured data — archetype, title, focus areas,
/// brief — and ADR-0005 says it must compile into the agent's *prompt context*.
/// Until M14 it only reached conversational turns: a task run got a prompt with
/// no persona at all, so a "Media & A/V quality" agent and a backend developer
/// were handed identical instructions for the same task.
pub(crate) struct Persona {
    pub name: String,
    /// Job title if set, else the archetype's human name.
    pub role: String,
    pub focus_areas: Vec<String>,
    /// One line about the field the agent works in, from its domain
    /// (ADR-0021). Empty for the general domain, which adds nothing.
    pub domain_context: String,
    pub brief: Option<String>,
    /// The line naming the tools this agent holds (ADR-0036), already
    /// worded; empty when none were granted.
    pub tools_line: String,
}

impl Persona {
    /// The "who you are" block that opens a task prompt. Empty only if the
    /// agent could not be loaded — never silently role-blind. `company` is
    /// [`crate::db::AppState::company_descriptor`]: an agent that knows whose
    /// writer it is does not reach for world knowledge about the name (M21).
    fn block(&self, company: &str) -> String {
        let mut s = format!("You are {}, the {} at {company}.", self.name, self.role);
        if !self.focus_areas.is_empty() {
            s.push_str(&format!(
                " What you are relied on for: {}.",
                self.focus_areas.join(", ")
            ));
        }
        if !self.domain_context.trim().is_empty() {
            s.push_str(&format!("\n{}", self.domain_context.trim()));
        }
        if let Some(brief) = self
            .brief
            .as_deref()
            .map(str::trim)
            .filter(|b| !b.is_empty())
        {
            s.push_str(&format!("\nYour brief: {brief}"));
        }
        s.push_str(&self.tools_line);
        s.push_str("\n\nWork in role: bring the judgement your role is hired for, and say so when the task strays outside it.");
        s
    }
}

/// (name, title, archetype name, traits JSON, custom_brief, domain patch JSON)
type PersonaRow = (
    String,
    Option<String>,
    String,
    String,
    Option<String>,
    Option<String>,
);

/// Load an agent's characterization for the prompt. Best-effort by design:
/// a missing archetype row must not stop work, it just costs the persona.
async fn load_persona(state: &AppState, agent_id: &str) -> Option<Persona> {
    let row: Option<PersonaRow> = sqlx::query_as(
        "SELECT a.name, a.title, ar.name, a.traits, a.custom_brief, d.traits_patch
         FROM agents a
         JOIN archetypes ar ON ar.id = a.archetype_id
         LEFT JOIN domains d ON d.id = a.domain_id
         WHERE a.id = ?",
    )
    .bind(agent_id)
    .fetch_optional(&state.pool)
    .await
    .ok()
    .flatten();
    let (name, title, archetype_name, traits, brief, domain_patch) = row?;
    // A LEFT JOIN: an agent hired before ADR-0021 has no domain, and works
    // exactly as it did — the line is simply absent from its prompt.
    let domain_context = domain_patch
        .and_then(|json| serde_json::from_str::<crate::domain::DomainPatch>(&json).ok())
        .map(|p| p.context)
        .unwrap_or_default();
    let focus_areas = serde_json::from_str::<Value>(&traits)
        .ok()
        .and_then(|v| {
            v.get("focus_areas").and_then(Value::as_array).map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
        })
        .unwrap_or_default();
    let tools_line = tools_line(state, &trait_tools(&traits));
    Some(Persona {
        name,
        role: title.unwrap_or(archetype_name),
        focus_areas,
        domain_context,
        brief,
        tools_line,
    })
}

#[derive(Debug, thiserror::Error)]
pub enum RunnerError {
    #[error("{0} not found")]
    NotFound(&'static str),
    #[error("{0}")]
    Invalid(String),
    #[error("task is not available for checkout")]
    Conflict,
    #[error("{0}")]
    Blocked(String),
    /// Refused, but Overmind itself knows the repair (ADR-0038 addendum):
    /// the message carries a machine-readable `remedy` the interface can
    /// offer as a button — the user approves, Overmind acts. Never a
    /// string-match on the English sentence.
    #[error("{message}")]
    Remediable {
        message: String,
        remedy: serde_json::Value,
    },
    /// Carries the two numbers a person needs to act (ADR-0046): until now it
    /// was a bare variant whose message named neither the cap nor the spend,
    /// so a refused start could not say what to raise or by how much.
    #[error("agent is over its monthly budget: {observed_cents} of {limit_cents} cents")]
    OverBudget {
        limit_cents: i64,
        observed_cents: i64,
    },
    #[error("git error: {0}")]
    Git(String),
    #[error(transparent)]
    Db(#[from] sqlx::Error),
}

/// What a start attempt did: actually launched a session, or (when the agent
/// is governance-gated) filed an approval and launched nothing.
pub enum StartResult {
    Started(StartOutcome),
    ApprovalRequired { approval_id: String },
}

pub struct StartOutcome {
    pub session_id: String,
    pub branch: String,
    pub workspace_path: String,
}

/// What of the accumulated text is worth showing a person while it streams
/// (ADR-0039 addendum). Chat agents answer with a JSON plan whose FIRST key
/// is `reply` — so the readable part is the reply string as it grows, JSON
/// syntax and escapes stripped. Prose before any JSON or fence shows as is.
pub fn draft_reply(accum: &str) -> Option<String> {
    if let Some(i) = accum.find("\"reply\"") {
        let rest = accum[i + 7..].trim_start().strip_prefix(':')?.trim_start();
        let rest = rest.strip_prefix('"')?;
        let mut out = String::new();
        let mut chars = rest.chars();
        while let Some(c) = chars.next() {
            match c {
                '\\' => match chars.next() {
                    Some('n') => out.push('\n'),
                    Some('t') => out.push('\t'),
                    Some('u') => {
                        let hex: String = chars.by_ref().take(4).collect();
                        if let Some(ch) =
                            u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32)
                        {
                            out.push(ch);
                        }
                    }
                    Some(other) => out.push(other),
                    None => break,
                },
                '"' => break,
                _ => out.push(c),
            }
        }
        return (!out.trim().is_empty()).then_some(out);
    }
    let cut = accum
        .find("```")
        .or_else(|| accum.find('{'))
        .unwrap_or(accum.len());
    let head = accum[..cut].trim();
    (!head.is_empty()).then(|| head.to_string())
}

/// What draining a narrated child produced: the same shape
/// `wait_with_output` gave, so both call sites keep their behaviour.
pub(crate) struct Drained {
    pub status: std::process::ExitStatus,
    pub stdout: String,
    pub stderr: String,
    /// Killed at its deadline: `stdout`/`stderr` are what it had said by then.
    pub timed_out: bool,
}

/// Wait for the child while reading its stdout line by line, narrating each
/// line's activity under `key` (ADR-0039). On timeout the child is killed and
/// `None` is returned. The narration is cleared by the caller — the run's end
/// clears it, however it ends.
pub(crate) async fn drain_narrating(
    state: &AppState,
    key: &str,
    mut child: tokio::process::Child,
    timeout_secs: u64,
    provider: &'static dyn crate::provider::Provider,
) -> std::io::Result<Drained> {
    use tokio::io::AsyncBufReadExt;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let state2 = state.clone();
    let key2 = key.to_string();
    // Shared with the readers rather than returned by them: a run killed at
    // its deadline may leave a grandchild holding the pipe open, so its reader
    // never ends -- and what it had read by then is the run's only account of
    // itself (ADR-0050 §4).
    let out_buf = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let err_buf = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let out_shared = out_buf.clone();
    let err_shared = err_buf.clone();
    let mut out_task = tokio::spawn(async move {
        // The reply as it streams (ADR-0039 addendum): text deltas accumulate
        // and the readable part rides as a `draft` activity, so the chat can
        // show the words appearing. Bounded — narration, not storage.
        let mut accum = String::new();
        if let Some(stdout) = stdout {
            let mut lines = tokio::io::BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                // Before the line becomes anything -- narration, stored output,
                // an error -- every credential Overmind knows is blotted out of
                // it (ADR-0051 decision 6): an agent can print its own key, and
                // a CLI's refusal sometimes echoes the one it refused.
                let line = crate::secrets::scrub(&line);
                if let Some(delta) = provider.text_delta(&line) {
                    if accum.len() < 64_000 {
                        accum.push_str(&delta);
                    }
                    if let Some(draft) = draft_reply(&accum) {
                        // Again on the whole draft: a key can arrive split
                        // across two deltas, whole in neither line.
                        let shown: String =
                            crate::secrets::scrub(&draft).chars().take(12_000).collect();
                        state2.set_activity(
                            &key2,
                            serde_json::json!({ "kind": "draft", "text": shown }),
                        );
                    }
                } else if let Some(activity) = provider.activity(&line) {
                    // A full-message text event repeats what the deltas already
                    // narrated: never let its 120-char preview shadow a live
                    // draft. Tool calls always win — they are new information.
                    let is_text = activity["kind"] == "text";
                    let is_tool = activity["kind"] == "tool";
                    if !(is_text && !accum.is_empty()) {
                        state2.set_activity(&key2, activity);
                    }
                    if is_tool {
                        accum.clear();
                    }
                }
                if let Ok(mut buf) = out_shared.lock() {
                    buf.push_str(&line);
                    buf.push('\n');
                }
            }
        }
    });
    let mut err_task = tokio::spawn(async move {
        if let Some(stderr) = stderr {
            let mut lines = tokio::io::BufReader::new(stderr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let line = crate::secrets::scrub(&line);
                if let Ok(mut buf) = err_shared.lock() {
                    buf.push_str(&line);
                    buf.push('\n');
                }
            }
        }
    });
    let take = |buf: &std::sync::Mutex<String>| {
        buf.lock()
            .map(|mut b| std::mem::take(&mut *b))
            .unwrap_or_default()
    };
    let waited =
        tokio::time::timeout(std::time::Duration::from_secs(timeout_secs), child.wait()).await;
    match waited {
        Err(_elapsed) => {
            let _ = child.kill().await;
            let status = child.wait().await;
            // A moment for the last lines already in the pipe, never more: a
            // grandchild may keep it open for good.
            let grace = std::time::Duration::from_millis(500);
            let _ = tokio::time::timeout(grace, async {
                let _ = (&mut out_task).await;
                let _ = (&mut err_task).await;
            })
            .await;
            out_task.abort();
            err_task.abort();
            let status = status?;
            Ok(Drained {
                status,
                stdout: take(&out_buf),
                stderr: take(&err_buf),
                timed_out: true,
            })
        }
        Ok(Err(e)) => {
            out_task.abort();
            err_task.abort();
            Err(e)
        }
        Ok(Ok(status)) => {
            let _ = out_task.await;
            let _ = err_task.await;
            Ok(Drained {
                status,
                stdout: take(&out_buf),
                stderr: take(&err_buf),
                timed_out: false,
            })
        }
    }
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339()
}

/// Where a run of `kind` is told to leave its handoff.
fn handoff_path(kind: ExecutionKind) -> String {
    match kind {
        ExecutionKind::Code => format!("{DELIVERABLES_DIR}/{HANDOFF_FILE}"),
        ExecutionKind::Knowledge => HANDOFF_FILE.to_string(),
    }
}

/// The bounds a run is told: 90 % of its time and 85 % of its money (ADR-0050
/// §10), and what to leave behind if it will not finish inside them.
fn advertised_bounds(timeout_secs: u64, ceiling_cents: Option<i64>, kind: ExecutionKind) -> String {
    let secs = timeout_secs * 9 / 10;
    let money = ceiling_cents
        .map(|c| {
            format!(
                " and about {} to spend",
                crate::governance::euros(c * 85 / 100)
            )
        })
        .unwrap_or_default();
    format!(
        "\n\nYou have about {secs} seconds{money} for this run. If you see you will not finish inside that, stop before it and write `{}`: what you did, what is still pending, and what you would do next -- the next attempt starts from it.",
        handoff_path(kind)
    )
}

/// The handoff the attempt just before this one left, as a prompt block --
/// only that one: after a run that finished, or a person's reset, an older
/// handoff describes work that is no longer where things stand. Nor from a run
/// that no longer held the task: the person took that work back.
async fn previous_handoff(state: &AppState, task_id: &str, session_id: &str) -> String {
    let last: Option<(Option<String>,)> = sqlx::query_as(
        "SELECT a.content FROM task_artifacts a
         JOIN agent_task_sessions ended ON ended.id = a.session_id AND ended.applied = 1
         WHERE a.kind = 'handoff' AND a.session_id = (
           SELECT s.id FROM agent_task_sessions s
           WHERE s.task_id = ? AND s.id IS NOT ?
           ORDER BY s.created_at DESC LIMIT 1)
         ORDER BY a.created_at DESC LIMIT 1",
    )
    .bind(task_id)
    .bind(session_id)
    .fetch_optional(&state.pool)
    .await
    .ok()
    .flatten();
    match last.and_then(|(c,)| c) {
        Some(text) if !text.trim().is_empty() => format!(
            "\n\nA previous attempt at this task stopped before finishing. What it handed on:\n\n{text}\n\nStart from there, not from the brief alone."
        ),
        _ => String::new(),
    }
}

/// The run's own handoff: `deliverables/HANDOFF.md` for a code run, the run
/// dir's own for a knowledge run. See [`read_own_file`].
async fn read_own_handoff(worktree: &std::path::Path, kind: ExecutionKind) -> Option<String> {
    let dir = match kind {
        ExecutionKind::Code => Some(DELIVERABLES_DIR),
        ExecutionKind::Knowledge => None,
    };
    read_own_file(worktree, dir, HANDOFF_FILE, MAX_HANDOFF_CHARS).await
}

/// A file the run left for the server, read without following a link anywhere
/// on the way.
///
/// The file sits in a directory the agent owns, and the server reading it is
/// not in the cage: a `HANDOFF.md`, a `MEETING_REQUEST.json` -- or a
/// `deliverables/` -- planted as a link would otherwise carry `~/.ssh` or
/// Overmind's own database into the drawer, the next prompt or a meeting. So
/// each step is opened `O_NOFOLLOW` from the one before (`openat`), leaving no
/// gap between checking a name and opening it; `O_NONBLOCK`, because a fifo
/// would otherwise wait for a writer that never comes; only a plain file with
/// one name is read, and only so much of it -- the shape `backup.rs` uses for the same
/// reason.
async fn read_own_file(
    worktree: &std::path::Path,
    dir: Option<&'static str>,
    name: &'static str,
    max_chars: usize,
) -> Option<String> {
    let worktree = worktree.to_path_buf();
    tokio::task::spawn_blocking(move || {
        use std::ffi::CString;
        use std::io::Read;
        use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
        use std::os::unix::fs::OpenOptionsExt;
        let open_at = |dir: &OwnedFd, name: &str, flags: libc::c_int| -> Option<OwnedFd> {
            let name = CString::new(name).ok()?;
            // SAFETY: `name` is a valid C string and `dir` an open descriptor;
            // a negative return is an error, never a descriptor to own.
            let fd = unsafe { libc::openat(dir.as_raw_fd(), name.as_ptr(), flags) };
            // SAFETY: a non-negative `fd` was just returned to us and is owned here.
            (fd >= 0).then(|| unsafe { OwnedFd::from_raw_fd(fd) })
        };
        let root: OwnedFd = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
            .open(&worktree)
            .ok()?
            .into();
        let dir = match dir {
            Some(sub) => open_at(
                &root,
                sub,
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW,
            )?,
            None => root,
        };
        let fd = open_at(
            &dir,
            name,
            libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK,
        )?;
        let file = std::fs::File::from(fd);
        let meta = file.metadata().ok()?;
        // A plain file with one name: `O_NOFOLLOW` stops a symbolic link, and
        // a hard link to a file outside the run would be that file.
        if !meta.is_file() || std::os::unix::fs::MetadataExt::nlink(&meta) != 1 {
            return None;
        }
        // Bytes, then text: the budget is four bytes a character, and a cut
        // there can split one, which a strict decode would answer with nothing.
        let mut bytes = Vec::new();
        file.take((max_chars * 4) as u64)
            .read_to_end(&mut bytes)
            .ok()?;
        let text: String = String::from_utf8_lossy(&bytes)
            .chars()
            .take(max_chars)
            .collect();
        (!text.trim().is_empty()).then_some(text)
    })
    .await
    .ok()
    .flatten()
}

/// Take away a name the run left in its own directory, as [`read_own_file`]
/// reads one: through the directory opened without following a link, so a run
/// dir swapped for a link loses nothing anywhere else.
async fn remove_own_file(worktree: &std::path::Path, name: &'static str) {
    let worktree = worktree.to_path_buf();
    let _ = tokio::task::spawn_blocking(move || {
        use std::os::fd::AsRawFd;
        use std::os::unix::fs::OpenOptionsExt;
        let Ok(root) = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
            .open(&worktree)
        else {
            return;
        };
        let Ok(name) = std::ffi::CString::new(name) else {
            return;
        };
        // SAFETY: `root` is an open directory and `name` a valid C string.
        // `unlinkat` without AT_REMOVEDIR takes a link away, never what it
        // names, and refuses a directory.
        unsafe { libc::unlinkat(root.as_raw_fd(), name.as_ptr(), 0) };
    })
    .await;
}

/// The last `n` characters of `s`, on a character boundary.
fn tail_chars(s: &str, n: usize) -> &str {
    match s.char_indices().rev().nth(n.saturating_sub(1)) {
        Some((i, _)) if n > 0 => &s[i..],
        _ => s,
    }
}

/// What a run stopped at a bound hands on: its own handoff when it wrote one
/// in time, else what Overmind can read from the state it left -- the files it
/// changed and the last thing it said. Never the agent's word for what it did
/// unless the agent wrote it, and then named as its own.
async fn handoff_text(ctx: &SessionContext, stop: &crate::i18n::Stop, output: &str) -> String {
    let lang = crate::i18n::company_language(&ctx.state, &ctx.company_id).await;
    let own = read_own_handoff(&ctx.worktree_dir, ctx.exec_kind).await;
    let changed: Option<Vec<String>> = if own.is_some() {
        None
    } else {
        match ctx.exec_kind {
            // The clone is the agent's, so this git runs in its cage
            // (ADR-0052). A failure must not read as "nothing changed".
            ExecutionKind::Code => {
                // A worktree from before, resumed across the upgrade, reads
                // its git dir as its diff does.
                let readable: Vec<PathBuf> = git_dir_from_before(
                    &ctx.state,
                    &ctx.task_id,
                    &ctx.session_id,
                    &ctx.worktree_dir,
                )
                .await
                .into_iter()
                .collect();
                git_in_run(
                    &ctx.state,
                    &crate::sandbox::Cage {
                        run_dir: &ctx.worktree_dir,
                        readable: &readable,
                    },
                    run_was_caged(&ctx.state, &ctx.session_id).await,
                    &["status", "--porcelain"],
                )
                .await
                .ok()
                .map(|out| {
                    out.lines()
                        .filter_map(|l| l.get(3..).map(str::to_string))
                        .collect()
                })
            }
            ExecutionKind::Knowledge => Some(
                files::collect_files(&ctx.worktree_dir, MAX_ARTIFACTS)
                    .await
                    .into_iter()
                    .map(|(rel, _)| files::safe_relative(&rel))
                    .filter(|r| !r.is_empty() && !r.starts_with(&format!("{INPUTS_DIR}/")))
                    .collect(),
            ),
        }
    };
    // What it *said*, not its wire format: a stream of JSON envelopes is read
    // back into text, and only lines that are not envelopes are kept as-is.
    let provider = crate::provider::current();
    let mut said = String::new();
    for line in output.lines() {
        if let Some(delta) = provider.text_delta(line) {
            said.push_str(&delta);
        } else if !line.trim_start().starts_with('{') {
            said.push_str(line);
            said.push('\n');
        }
    }
    // Every line was scrubbed on its way in, but deltas joined here can
    // reassemble a key that no single line held whole.
    let said = crate::secrets::scrub(&said);
    crate::i18n::handoff(
        &lang,
        &crate::i18n::Handoff {
            stop,
            own: own.as_deref(),
            changed: changed.as_deref(),
            code_run: ctx.exec_kind == ExecutionKind::Code,
            said: tail_chars(said.trim(), HANDOFF_TAIL_CHARS),
        },
    )
}

/// Last 12 hex chars of a UUID — the random tail. UUIDv7's *leading* bytes
/// are a millisecond timestamp, so ids minted in the same millisecond share
/// their prefix; the tail is what actually distinguishes them. Used only for
/// human-readable branch names; uniqueness rides on the full session id.
fn tag(id: &str) -> &str {
    let trimmed = id.trim_end_matches('-');
    trimmed
        .get(trimmed.len().saturating_sub(12)..)
        .unwrap_or(id)
}

async fn git(cwd: &Path, args: &[&str]) -> Result<String, RunnerError> {
    // No time limit: nothing here is the agent's, and cloning a large
    // repository from a slow disk is allowed to be slow.
    Ok(run_git(git_command(cwd, args), None)
        .await?
        .trim()
        .to_string())
}

/// The command [`git`] runs.
fn git_command(cwd: &Path, args: &[&str]) -> Command {
    // The path is declared safe for this one invocation (M23). Since the uid
    // split of ADR-0029 the agent commits as uid 10001 while the server asks
    // git questions as root, and git refuses a repository owned by another
    // user -- "dubious ownership" -- which broke every code task's diff in
    // the image. The declaration is exact, not `*`: the server only ever
    // points git at a clone it created or a workspace the operator
    // mounted, and this narrows the exception to precisely that path.
    //
    // Only over state that is the server's: the operator's repository, which
    // no cage grants (ADR-0052), and a run's clone before the agent has had
    // it. Anything after the agent goes through [`git_in_run`].
    let mut cmd = server_git(Path::new("/dev/null"));
    cmd.arg("-c")
        .arg(format!("safe.directory={}", cwd.display()))
        .args(args)
        .current_dir(cwd);
    cmd
}

/// What git never runs, over anything. They cost nothing, and over a run's files
/// they are not the boundary ([`caged_git`]).
const GIT_RUNS_NOTHING: [&str; 4] = [
    "-c",
    "core.hooksPath=/dev/null",
    "-c",
    "core.fsmonitor=false",
];

/// Git as the server runs it: on none of the host's configuration (ADR-0053).
///
/// The host's `~/.gitconfig` and `~/.config/git/config` are the operator's for
/// their own git. A `core.hooksPath` or an `init.templateDir` there is not meant
/// for a clone the server makes for an agent, and on a native instance they are
/// a place something else may have written. `global_config` is always
/// Overmind's own: `/dev/null`, or the clone's [`SafeDirectoryConfig`].
///
/// Not [`crate::sandbox::git_isolation`]: this git has to keep working on the
/// operator's repository, so it takes that one's configuration and not its
/// identity, its transport or its credential resets.
fn server_git(global_config: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.env("GIT_CONFIG_GLOBAL", global_config)
        .env("GIT_CONFIG_SYSTEM", "/dev/null")
        .args(GIT_RUNS_NOTHING)
        // Read from `~/.config/git` whatever the two variables above say.
        .args([
            "-c",
            "core.excludesFile=/dev/null",
            "-c",
            "core.attributesFile=/dev/null",
        ]);
    cmd
}

/// How long git over a run's files may take ([`caged_git`]). A diff someone
/// opened must not hold forever on a command an agent planted.
const CAGED_GIT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(600);

/// Run a git command to its end, or to `limit`, and return what it printed --
/// untrimmed, since `status --porcelain` starts with a space.
async fn run_git(
    mut cmd: Command,
    limit: Option<std::time::Duration>,
) -> Result<String, RunnerError> {
    cmd.stdout(Stdio::piped());
    run_spawned(cmd, limit).await
}

/// [`run_git`] for a command whose stdout the caller has already pointed
/// somewhere. Not `output()`, which would quietly put it back on a pipe.
async fn run_spawned(
    mut cmd: Command,
    limit: Option<std::time::Duration>,
) -> Result<String, RunnerError> {
    cmd.stdin(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let child = cmd
        .spawn()
        .map_err(|e| RunnerError::Git(format!("failed to run git: {e}")))?;
    let waited = child.wait_with_output();
    let out = match limit {
        Some(limit) => tokio::time::timeout(limit, waited)
            .await
            .map_err(|_| RunnerError::Git(format!("git did not finish in {}s", limit.as_secs())))?,
        None => waited.await,
    }
    .map_err(|e| RunnerError::Git(format!("failed to run git: {e}")))?;
    if !out.status.success() {
        return Err(RunnerError::Git(
            String::from_utf8_lossy(&out.stderr).trim().to_string(),
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Git over a run's files once the agent has had them, run in the run's own
/// cage (ADR-0052).
///
/// The clone is the agent's: its config can name a `core.fsmonitor`, a clean
/// filter, a `textconv` driver, and that list has no end, so no key is trusted
/// to be absent. This git runs with the run's confinement and without the
/// adapter's credentials, and a planted command runs with the agent's reach --
/// nothing it could not do in its own run.
///
/// Where this machine has no cage, the answer is the run's own: a run that was
/// never caged already worked with the server's reach, and this git has no
/// more; a run that was caged is refused, never read uncaged
/// (`agent_task_sessions.caged`).
///
/// `core.fsmonitor=false` and `core.hooksPath=/dev/null` stay because they cost
/// nothing. They are not the boundary.
fn caged_git(
    state: &AppState,
    cage: &crate::sandbox::Cage<'_>,
    run_was_caged: bool,
    args: &[&str],
) -> Result<Command, RunnerError> {
    let held = crate::sandbox::confinement(&state.config, cage);
    if !held.is_real() && run_was_caged {
        return Err(RunnerError::Invalid(
            "this run was caged and there is no cage on this machine to read \
             its git in: a caged run's files are not read by the server uncaged"
                .into(),
        ));
    }
    // The arguments ride after the script as `$@`, so no path is ever quoted
    // into shell text.
    let mut cmd =
        crate::sandbox::command_without_credentials(&state.config, &held, r#"exec git "$@""#);
    cmd.arg("git")
        .arg("-c")
        .arg(format!("safe.directory={}", cage.run_dir.display()))
        .args(GIT_RUNS_NOTHING)
        .args(args)
        .current_dir(cage.run_dir);
    // The cage denies `~/.gitconfig`, and git reads it before anything else.
    for (k, v) in crate::sandbox::git_isolation() {
        cmd.env(k, v);
    }
    Ok(cmd)
}

async fn git_in_run(
    state: &AppState,
    cage: &crate::sandbox::Cage<'_>,
    run_was_caged: bool,
    args: &[&str],
) -> Result<String, RunnerError> {
    run_git(
        caged_git(state, cage, run_was_caged, args)?,
        Some(CAGED_GIT_TIMEOUT),
    )
    .await
}

/// Was any run of this session caged? Unknown -- a session from before the
/// column, or a write that failed -- reads as yes: nobody can say it was not.
async fn run_was_caged(state: &AppState, session_id: &str) -> bool {
    let caged: Option<(Option<i64>,)> =
        sqlx::query_as("SELECT caged FROM agent_task_sessions WHERE id = ?")
            .bind(session_id)
            .fetch_optional(&state.pool)
            .await
            .ok()
            .flatten();
    !matches!(caged, Some((Some(0),)))
}

/// Check a task out for an agent and launch the session.
///
/// The checkout is a single conditional UPDATE (`status = 'todo'` →
/// `in_progress`): of N concurrent attempts exactly one affects a row and
/// wins; the others get `Conflict`. Budget enforcement, checkout, session
/// creation and audit events commit in one transaction; the process itself
/// runs afterwards in a background task that finalizes the session.
///
/// Governance (ADR-0012): a `requires_approval` agent files an approval and
/// launches nothing unless `bypass_approval` (i.e. the approval was granted);
/// a start that would push the agent past its monthly budget is stopped here,
/// atomically, and recorded as a budget incident.
/// The goal a company's `code` tasks attach to, or `None` when that is not
/// Overmind's to decide.
///
/// The frontend has always resolved this (`web/src/lib/repo.ts` creates it,
/// `CreateTaskDialog` passes it) and the server never did, which is how tasks
/// opened by an agent came out orphaned — see the addendum to
/// [ADR-0008](../../../docs/adr/0008-execution-sessions-and-atomic-checkout.md).
///
/// One rule, applied here and again at start: **never guess which repository,
/// filing within one is fine.** So a second repo-backed project makes this
/// `None` — which codebase an agent works in is a decision with consequences,
/// and the task is better visibly unattached than quietly attached to the wrong
/// thing. Choosing among several goals of the *same* project only decides where
/// the task is filed, so the oldest wins and a human can move it.
pub(crate) async fn default_goal(state: &AppState, company_id: &str) -> Option<String> {
    let projects: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT w.project_id FROM project_workspaces w
         JOIN projects p ON p.id = w.project_id
         WHERE p.company_id = ? AND w.is_primary = 1",
    )
    .bind(company_id)
    .fetch_all(&state.pool)
    .await
    .ok()?;
    let [project_id] = projects.as_slice() else {
        return None;
    };
    sqlx::query_scalar("SELECT id FROM goals WHERE project_id = ? ORDER BY created_at, id LIMIT 1")
        .bind(project_id)
        .fetch_optional(&state.pool)
        .await
        .ok()
        .flatten()
}

/// File the approval that starts a task, and tell the human (ADR-0020): an
/// approval nobody sees is an agent stuck waiting forever. Used by the
/// governance gate and by [`offer_start`] for agents that act with approval.
pub(crate) async fn file_start_approval(
    state: &AppState,
    company_id: &str,
    task_id: &str,
    agent_id: &str,
    title: &str,
) -> Result<String, RunnerError> {
    let approval_id = uuid::Uuid::now_v7().to_string();
    // The summary in the company's language, read before the write
    // transaction opens (M23, carried).
    let lang = crate::i18n::company_language(state, company_id).await;
    let mut tx = state.write_tx().await?;
    sqlx::query(
        "INSERT INTO approvals (id, company_id, type, status, payload, summary, created_at)
         VALUES (?, ?, 'task_start', 'pending', ?, ?, ?)",
    )
    .bind(&approval_id)
    .bind(company_id)
    .bind(json!({ "task_id": task_id, "agent_id": agent_id }).to_string())
    .bind(crate::i18n::start_task_summary(&lang, title))
    .bind(now())
    .execute(&mut *tx)
    .await?;
    audit::append(
        &mut tx,
        Some(company_id),
        Some(task_id),
        event_kind::APPROVAL_REQUESTED,
        &json!({ "approval_id": approval_id, "agent_id": agent_id, "type": "task_start" }),
    )
    .await?;
    // Reach the human the same way a meeting request does (ADR-0020): an
    // approval nobody sees is an agent stuck waiting forever.
    let who: Option<(String,)> = sqlx::query_as("SELECT name FROM agents WHERE id = ?")
        .bind(agent_id)
        .fetch_optional(&mut *tx)
        .await?;
    let who = who.map(|(n,)| n).unwrap_or_else(|| "An agent".into());
    let notification = crate::notify::post(
        &mut tx,
        company_id,
        crate::notify::New {
            kind: crate::notify::kind::APPROVAL_REQUESTED,
            title: &format!("{who} wants to start a task"),
            body: &format!(
                "Task: {title}\n\nThis agent is gated: it starts only once you approve."
            ),
            params: serde_json::json!({ "agent": who, "task": title }),
            agent_id: Some(agent_id),
            subject: Some(("task", task_id)),
            approval_id: Some(&approval_id),
        },
    )
    .await?;
    tx.commit().await?;
    state.notify(company_id);
    crate::notify::deliver(state, company_id, &notification);
    Ok(approval_id)
}

/// A dependency delivered: hand its artifacts to every task waiting on it,
/// and offer each one a start (M30, ADR-0042). The handoff copies the
/// artifact files into the dependent's attachments — the same table the
/// run's `place_inputs` already reads — so the dependent opens with the
/// dependency's deliverables in its working directory.
pub(crate) async fn release_dependents(
    state: &AppState,
    task_id: &str,
    session_id: &str,
) -> Result<(), RunnerError> {
    let dependents: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT id, assignee_agent_id FROM tasks
         WHERE depends_on = ? AND status IN ('backlog', 'todo')",
    )
    .bind(task_id)
    .fetch_all(&state.pool)
    .await?;
    if dependents.is_empty() {
        return Ok(());
    }
    let artifacts: Vec<(String, String, Option<String>, i64)> = sqlx::query_as(
        "SELECT title, mime, file_path, size_bytes FROM task_artifacts
         WHERE session_id = ? AND file_path IS NOT NULL",
    )
    .bind(session_id)
    .fetch_all(&state.pool)
    .await?;
    for (dep_id, assignee) in dependents {
        for (title, mime, file_path, size) in &artifacts {
            let Some(path) = file_path else { continue };
            let mut tx = state.write_tx().await?;
            sqlx::query(
                "INSERT INTO attachments
                 (id, conversation_id, task_id, message_id, origin, filename, mime, size_bytes, path, created_at)
                 VALUES (?, NULL, ?, NULL, 'agent', ?, ?, ?, ?, ?)",
            )
            .bind(uuid::Uuid::now_v7().to_string())
            .bind(&dep_id)
            .bind(title)
            .bind(mime)
            .bind(size)
            .bind(path)
            .bind(now())
            .execute(&mut *tx)
            .await?;
            tx.commit().await?;
        }
        // The dependency is met: the row no longer gates anything, and a
        // second completion of the same task must not re-trigger.
        sqlx::query("UPDATE tasks SET depends_on = NULL WHERE id = ?")
            .bind(&dep_id)
            .execute(&state.pool)
            .await?;
        if let Some(assignee) = assignee
            && let Err(e) = boxed_offer_start(state, &dep_id, &assignee).await
        {
            eprintln!("dependent {dep_id} could not be offered: {e}");
        }
    }
    Ok(())
}

/// [`offer_start`], type-erased: the release path runs inside a session that
/// `start_task` spawned, and an opaque future that (transitively) contains
/// itself is a cycle — a boxed dyn future is not.
fn boxed_offer_start<'a>(
    state: &'a AppState,
    task_id: &'a str,
    agent_id: &'a str,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<Offer, RunnerError>> + Send + 'a>> {
    Box::pin(offer_start(state, task_id, agent_id))
}

/// Start (or relaunch) an existing open task on the CEO's word (M30):
/// `blocked` returns to the queue first — a relaunch is exactly that — and
/// the start goes through [`offer_start`]'s autonomy gates like any other.
pub(crate) async fn start_existing(
    state: &AppState,
    company_id: &str,
    title: &str,
) -> Result<Started, RunnerError> {
    let task: Option<(String, String, Option<String>)> = sqlx::query_as(
        "SELECT id, status, assignee_agent_id FROM tasks
         WHERE company_id = ? AND title = ? AND status NOT IN ('done', 'cancelled')
         ORDER BY created_at DESC LIMIT 1",
    )
    .bind(company_id)
    .bind(title)
    .fetch_optional(&state.pool)
    .await?;
    let Some((task_id, status, assignee)) = task else {
        return Ok(Started::NoSuchTask);
    };
    // Status before assignee, the same order the digest path uses: an
    // in-progress task whose assignee row is empty is *running*, and calling
    // it "nobody is on it" is the false report this milestone removes.
    if matches!(status.as_str(), "in_progress" | "in_review") {
        return Ok(Started::AlreadyRunning);
    }
    let Some(assignee) = assignee else {
        return Ok(Started::NobodyOnIt);
    };
    if status != "todo" {
        sqlx::query("UPDATE tasks SET status = 'todo', updated_at = ? WHERE id = ?")
            .bind(now())
            .bind(&task_id)
            .execute(&state.pool)
            .await?;
    }
    Ok(Started::Offered(
        offer_start(state, &task_id, &assignee).await?,
    ))
}

/// What asking for a start by title actually did (ADR-0046).
///
/// It used to be `Option<Offer>`, and `None` meant two different facts with
/// two different remedies — no open task carries that title, or one does and
/// nobody is on it. The caller cannot act on a shrug, and the CEO reported
/// both as "running".
#[derive(Debug)]
pub enum Started {
    /// No open task on the board carries that title.
    NoSuchTask,
    /// It is already under way — running, or waiting for review.
    AlreadyRunning,
    /// The task is there and has nobody assigned, so there is nobody to start.
    NobodyOnIt,
    /// It reached the autonomy gates, and this is what they said.
    Offered(Offer),
}

/// What offering a start did (ADR-0038).
#[derive(Debug)]
pub enum Offer {
    /// The agent acts within budget: the task is running.
    Started,
    /// The agent acts with approval: the start sits in the inbox.
    Asked { approval_id: String },
    /// The agent only proposes: a human starts it, nobody is asked.
    Waiting,
}

/// Send a freshly opened task to work the way its agent's autonomy says
/// (ADR-0038). Until this existed a task the CEO planned for an agent that
/// "acts with approval" asked nobody for approval, and sat in `todo` until a
/// human found the button — measured on the owner's first real brief.
pub async fn offer_start(
    state: &AppState,
    task_id: &str,
    agent_id: &str,
) -> Result<Offer, RunnerError> {
    let agent: Option<(String, String, String)> = sqlx::query_as(
        "SELECT a.company_id, a.traits, t.title FROM agents a
         JOIN tasks t ON t.id = ? AND t.company_id = a.company_id
         WHERE a.id = ?",
    )
    .bind(task_id)
    .bind(agent_id)
    .fetch_optional(&state.pool)
    .await?;
    let Some((company_id, traits, title)) = agent else {
        return Err(RunnerError::NotFound("agent"));
    };
    let autonomy = serde_json::from_str::<Value>(&traits)
        .ok()
        .and_then(|v| {
            v.get("autonomy")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_default();
    match autonomy.as_str() {
        "act_within_budget" => match start_task(state, task_id, agent_id, false).await? {
            StartResult::Started(_) => Ok(Offer::Started),
            StartResult::ApprovalRequired { approval_id } => Ok(Offer::Asked { approval_id }),
        },
        "act_with_approval" => {
            let approval_id =
                file_start_approval(state, &company_id, task_id, agent_id, &title).await?;
            Ok(Offer::Asked { approval_id })
        }
        _ => Ok(Offer::Waiting),
    }
}

pub async fn start_task(
    state: &AppState,
    task_id: &str,
    agent_id: &str,
    bypass_approval: bool,
) -> Result<StartResult, RunnerError> {
    // Resolve task -> goal -> project -> primary workspace.
    let task: Option<(String, Option<String>, String, String, String, String)> = sqlx::query_as(
        "SELECT company_id, goal_id, title, description, status, execution_kind FROM tasks WHERE id = ?",
    )
    .bind(task_id)
    .fetch_optional(&state.pool)
    .await?;
    let Some((company_id, goal_id, title, description, status, exec_kind_str)) = task else {
        return Err(RunnerError::NotFound("task"));
    };
    if status != "todo" {
        return Err(RunnerError::Conflict);
    }
    let exec_kind = ExecutionKind::parse(&exec_kind_str).unwrap_or_default();

    // Who you are asking comes before what the job needs: these checks are
    // cheap, and "this agent cannot do code work" is a more useful answer than
    // "the project has no workspace" when both are true.
    let agent: Option<(String, String, i64)> = sqlx::query_as(
        "SELECT traits, status, requires_approval FROM agents WHERE id = ? AND company_id = ?",
    )
    .bind(agent_id)
    .bind(&company_id)
    .fetch_optional(&state.pool)
    .await?;
    let Some((agent_traits, agent_status, requires_approval)) = agent else {
        return Err(RunnerError::NotFound("agent"));
    };
    if agent_status != "active" {
        return Err(RunnerError::Blocked(format!("agent is {agent_status}")));
    }

    // Capability gate (M14 / ADR-0005). The only enforcement that is honest
    // here: we cannot police what the spawned CLI does, but we can refuse to
    // hand it work it was never characterized for. A researcher does not get
    // put on a code task — not by you, not by a teammate that assigned it one.
    let required = crate::domain::perm::for_execution_kind(exec_kind);
    if !trait_permissions(&agent_traits)
        .iter()
        .any(|p| p == required)
    {
        return Err(RunnerError::Blocked(format!(
            "this agent is not characterized for {exec_kind_str} work (missing `{required}`)"
        )));
    }

    // Multimodal gate (ADR-0021). Same shape as the capability gate above, and
    // the same honesty about what it is: not a claim that the spawned CLI
    // cannot open a PNG, but a refusal to hand an agent material it was never
    // characterized to judge. A researcher who has never been asked to look at
    // anything should not silently become the one grading your projector.
    if !trait_multimodal(&agent_traits) {
        let visual: Vec<String> = task_inputs(state, task_id)
            .await
            .into_iter()
            .filter(|(_, mime, _, _)| crate::files::is_visual(mime))
            .map(|(name, _, _, _)| name)
            .collect();
        if !visual.is_empty() {
            return Err(RunnerError::Remediable {
                message: format!(
                    "this task carries material to look at ({}) and this agent is not characterized for visual work",
                    visual.join(", ")
                ),
                // The repair Overmind can apply itself: one traits patch.
                remedy: serde_json::json!({
                    "kind": "grant_multimodal",
                    "agent_id": agent_id,
                }),
            });
        }
    }

    // Account gate (ADR-0051 decision 4). Without an active account for this
    // provider, the CLI would fall back on the host's login. Refuse the start
    // up front with a remedy that opens the accounts panel. The row is enough
    // here: the secret is read once, at the spawn, where a failure to read it
    // has its own outcome.
    let model = trait_model(&agent_traits);
    let vendor = crate::model::provider_of(&model).unwrap_or("anthropic");
    if crate::accounts::active(&state.pool, vendor)
        .await?
        .is_none()
    {
        let (message, remedy) = crate::accounts::no_payer(state, &company_id, vendor).await;
        return Err(RunnerError::Remediable { message, remedy });
    }

    // A `code` run needs a git repo to branch a worktree from; a `knowledge`
    // run (ADR-0017) works in a scratch dir and needs neither goal nor workspace.
    let workspace: Option<(String, Option<String>)> = match exec_kind {
        ExecutionKind::Code => Some(code_workspace(state, &company_id, goal_id.as_deref()).await?),
        ExecutionKind::Knowledge => None,
    };

    // Governance gate: file an approval and launch nothing.
    if requires_approval != 0 && !bypass_approval {
        let approval_id =
            file_start_approval(state, &company_id, task_id, agent_id, &title).await?;
        return Ok(StartResult::ApprovalRequired { approval_id });
    }

    let budget = trait_budget_cents(&agent_traits);
    // Priced by this agent's own ledger (M26, ADR-0035), read before the
    // write transaction opens: a read that can wait on nothing.
    let estimate = {
        let mut conn = state.pool.acquire().await?;
        crate::governance::estimate_cents(
            &mut conn,
            agent_id,
            crate::governance::SpendKind::Task,
            state.config.start_estimate_cents,
        )
        .await?
        .cents
    };

    // Where the brain stands before this run touches anything (ADR-0026).
    // Taken OUTSIDE the transaction on purpose: it is an MCP round-trip to
    // another process, and holding a write lock across one would let a slow or
    // hung memory provider stall every checkout on the server. `None` is
    // ordinary — memory off, tool absent, call failed — and simply means this
    // run gets no collision window.
    let brain_watermark = state
        .memory_for(&company_id)
        .await
        .watermark(&company_id)
        .await;

    let session_id = uuid::Uuid::now_v7().to_string();
    // `code`: a git branch + worktree dir. `knowledge`: no branch, a scratch dir.
    // Branch uniqueness rides on the full session id (globally unique); the task
    // tag only makes it human-recognizable.
    let (branch, work_dir): (String, PathBuf) = match exec_kind {
        ExecutionKind::Code => (
            format!("overmind/task-{}-sess-{}", tag(task_id), session_id),
            state.config.runs_dir().join("worktrees").join(&session_id),
        ),
        ExecutionKind::Knowledge => (
            String::new(),
            state.config.runs_dir().join("sessions").join(&session_id),
        ),
    };
    let work_dir_str = work_dir.to_string_lossy().into_owned();

    let mut tx = state.write_tx().await?;

    // Budget check, atomic with checkout. spent (this month) + reserved
    // (in-flight) + this run's estimate must fit under the cap.
    // One arithmetic, shared with conversational turns (ADR-0022) — a second
    // implementation of "does this fit" is a second thing to drift.
    let check = governance::check(&mut tx, agent_id, budget, estimate).await?;
    if !check.fits {
        // Record the incident and commit that alone; the task is untouched.
        governance::record_overrun(&mut tx, &company_id, agent_id, Some(task_id), &check).await?;
        tx.commit().await?;
        state.notify(&company_id);
        return Err(RunnerError::OverBudget {
            limit_cents: check.cap,
            observed_cents: check.observed(),
        });
    }

    // Atomic checkout: exactly one concurrent caller wins this UPDATE, and the
    // task records that this run holds it (see `owns`).
    let checked_out =
        sqlx::query("UPDATE tasks SET status = 'in_progress', assignee_agent_id = ?, run_session_id = ?, updated_at = ? WHERE id = ? AND status = 'todo'")
            .bind(agent_id)
            .bind(&session_id)
            .bind(now())
            .bind(task_id)
            .execute(&mut *tx)
            .await?;
    if checked_out.rows_affected() != 1 {
        return Err(RunnerError::Conflict);
    }
    sqlx::query(
        "INSERT INTO agent_task_sessions (id, task_id, agent_id, adapter_type, status, branch, workspace_path, reserved_cents, brain_watermark, caged, created_at)
         VALUES (?, ?, ?, 'claude_code', 'queued', ?, ?, ?, ?, 0, ?)",
    )
    .bind(&session_id)
    .bind(task_id)
    .bind(agent_id)
    .bind(&branch)
    .bind(&work_dir_str)
    .bind(estimate)
    .bind(brain_watermark.as_deref())
    .bind(now())
    .execute(&mut *tx)
    .await?;
    audit::append(
        &mut tx,
        Some(&company_id),
        Some(task_id),
        event_kind::TASK_TRANSITIONED,
        &json!({ "from": "todo", "to": "in_progress", "assignee_agent_id": agent_id }),
    )
    .await?;
    audit::append(
        &mut tx,
        Some(&company_id),
        Some(task_id),
        event_kind::SESSION_STARTED,
        &json!({ "session_id": session_id, "agent_id": agent_id, "branch": branch }),
    )
    .await?;
    tx.commit().await?;
    state.notify(&company_id);

    let ctx = SessionContext {
        state: state.clone(),
        session_id: session_id.clone(),
        task_id: task_id.to_string(),
        company_id,
        agent_id: agent_id.to_string(),
        persona: load_persona(state, agent_id).await,
        worktree_dir: work_dir,
        title,
        description,
        agent_traits,
        exec_kind,
    };
    let fresh = match exec_kind {
        ExecutionKind::Code => {
            let (repo_cwd, default_ref) =
                workspace.expect("a code run resolved a primary workspace above");
            FreshSpec::Code(CloneSpec {
                repo_cwd: PathBuf::from(repo_cwd),
                default_ref,
                branch: branch.clone(),
            })
        }
        ExecutionKind::Knowledge => FreshSpec::Knowledge,
    };
    register(state, &session_id);
    tokio::spawn(async move {
        run_session(ctx, Mode::Fresh(fresh)).await;
    });

    Ok(StartResult::Started(StartOutcome {
        session_id,
        branch,
        workspace_path: work_dir_str,
    }))
}

/// The repository a `code` task works in, and the ref it starts from: its
/// goal's primary workspace.
async fn code_workspace(
    state: &AppState,
    company_id: &str,
    goal_id: Option<&str>,
) -> Result<(String, Option<String>), RunnerError> {
    let ws: Option<(String, Option<String>)> = match goal_id {
        Some(goal_id) => {
            sqlx::query_as(
                "SELECT w.cwd, w.default_ref FROM project_workspaces w
                 JOIN goals g ON g.project_id = w.project_id
                 WHERE g.id = ? AND w.is_primary = 1",
            )
            .bind(goal_id)
            .fetch_optional(&state.pool)
            .await?
        }
        // An orphan — opened before a repo was connected, or by a build
        // that did not attach it. When the company has exactly one
        // repository there is nothing to decide, so decide it; when it
        // has several, the choice is genuinely the user's and guessing
        // would run an agent against the wrong codebase.
        None => {
            let repos: Vec<(String, Option<String>)> = sqlx::query_as(
                "SELECT w.cwd, w.default_ref FROM project_workspaces w
                 JOIN projects p ON p.id = w.project_id
                 WHERE p.company_id = ? AND w.is_primary = 1
                 ORDER BY w.cwd",
            )
            .bind(company_id)
            .fetch_all(&state.pool)
            .await?;
            if repos.len() > 1 {
                return Err(RunnerError::Invalid(
                    "this task is not attached to a project, and the company has more \
                     than one repository: attach it to a goal first"
                        .into(),
                ));
            }
            repos.into_iter().next()
        }
    };
    ws.ok_or_else(|| {
        RunnerError::Invalid("no repository to work in: connect one to this company first".into())
    })
}

/// [`code_workspace`] for a task already under way: where its run's branch
/// goes back to, and where a session from before ADR-0052 kept its git dir.
async fn task_workspace(
    state: &AppState,
    task_id: &str,
) -> Result<(String, Option<String>), RunnerError> {
    let task: Option<(String, Option<String>)> =
        sqlx::query_as("SELECT company_id, goal_id FROM tasks WHERE id = ?")
            .bind(task_id)
            .fetch_optional(&state.pool)
            .await?;
    let Some((company_id, goal_id)) = task else {
        return Err(RunnerError::NotFound("task"));
    };
    code_workspace(state, &company_id, goal_id.as_deref()).await
}

/// The monthly budget cap from an agent's serialized traits (0 = uncapped).
pub(crate) fn trait_budget_cents(traits_json: &str) -> i64 {
    serde_json::from_str::<Value>(traits_json)
        .ok()
        .and_then(|v| v.get("monthly_budget_cents").and_then(Value::as_i64))
        .unwrap_or(0)
}

/// What the agent is allowed to do. An unreadable traits blob yields none —
/// fail closed: an agent we cannot characterize gets no work.
fn trait_permissions(traits_json: &str) -> Vec<String> {
    serde_json::from_str::<Value>(traits_json)
        .ok()
        .and_then(|v| {
            v.get("permissions").and_then(Value::as_array).map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
        })
        .unwrap_or_default()
}

/// Whether the agent is characterized to work with visual material (ADR-0021).
/// An unreadable traits blob yields `false`, on the same fail-closed grounds as
/// [`trait_permissions`].
pub(crate) fn trait_multimodal(traits_json: &str) -> bool {
    serde_json::from_str::<Value>(traits_json)
        .ok()
        .and_then(|v| v.get("multimodal").and_then(Value::as_bool))
        .unwrap_or(false)
}

/// Which model runs this agent. Falls back to the catalog default rather than
/// to nothing: a traits blob we cannot read is a reason to run the agent
/// plainly, not a reason to invoke the CLI with an empty `--model`.
/// The tools an agent holds (ADR-0036), read off its traits. Unreadable
/// traits yield none -- the same graceful reading every trait helper does.
pub(crate) fn trait_tools(traits_json: &str) -> Vec<String> {
    serde_json::from_str::<Value>(traits_json)
        .ok()
        .and_then(|v| {
            v.get("tools").and_then(Value::as_array).map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
        })
        .unwrap_or_default()
}

/// The line that tells an agent what it holds (ADR-0036): a granted tool is
/// something it is *meant* to use, not something it discovers in a menu.
/// Empty when nothing was granted.
pub(crate) fn tools_line(state: &AppState, tools: &[String]) -> String {
    let named: Vec<String> = tools
        .iter()
        .filter(|t| state.config.agent_tools.contains(t))
        .map(|t| match state.config.agent_tools.description(t) {
            Some(d) => format!("{t} — {d}"),
            None => t.clone(),
        })
        .collect();
    if named.is_empty() {
        String::new()
    } else {
        format!(
            "\nTools granted to you (MCP servers, already connected): {}. Use them when the work calls for them.",
            named.join("; ")
        )
    }
}

pub(crate) fn trait_model(traits_json: &str) -> String {
    serde_json::from_str::<Value>(traits_json)
        .ok()
        .and_then(|v| v.get("model").and_then(Value::as_str).map(str::to_string))
        .filter(|m| crate::model::is_known(m))
        .unwrap_or_else(|| crate::model::default_model().id.to_string())
}

pub(crate) fn trait_reasoning_effort(traits_json: &str) -> Option<String> {
    serde_json::from_str::<Value>(traits_json)
        .ok()
        .and_then(|v| {
            v.get("reasoning_effort")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .filter(|s| !s.is_empty())
}

pub(crate) fn agent_command(
    state: &AppState,
    provider: &dyn crate::provider::Provider,
    caged: bool,
    mcp_config: Option<&Path>,
    ceiling_cents: Option<i64>,
) -> String {
    // Told, not composed: a configured command is run exactly as written, and
    // no provider is consulted about it. Same reason `economy.rs` will not
    // interrogate a custom adapter — we did not write it and it signed no
    // contract with us.
    if let Some(configured) = state.config.agent_cmd.clone() {
        return configured;
    }
    // Only when there is something to promise: an uncapped agent gets no
    // ceiling, and a zero one would refuse the run at its first token — the
    // gate has already decided whether it may start at all.
    let bound = ceiling_cents
        .filter(|c| *c > 0)
        .map(|cents| crate::provider::Bound::Money { cents });
    provider.invoke(&crate::provider::TurnSpec {
        caged,
        mcp_config,
        bound,
    })
}

/// Resume a session that is marked queued/running in the DB but has no live
/// runner in this process (server restart, crashed runner). Called by the
/// heartbeat scheduler.
pub async fn resume_session(state: &AppState, session_id: &str) -> Result<(), RunnerError> {
    let session: Option<(String, String, String)> = sqlx::query_as(
        "SELECT task_id, agent_id, workspace_path FROM agent_task_sessions WHERE id = ?",
    )
    .bind(session_id)
    .fetch_optional(&state.pool)
    .await?;
    let Some((task_id, agent_id, workspace_path)) = session else {
        return Err(RunnerError::NotFound("session"));
    };
    let task: Option<(String, String, String, String)> = sqlx::query_as(
        "SELECT company_id, title, description, execution_kind FROM tasks WHERE id = ?",
    )
    .bind(&task_id)
    .fetch_optional(&state.pool)
    .await?;
    let Some((company_id, title, description, exec_kind_str)) = task else {
        return Err(RunnerError::NotFound("task"));
    };
    let exec_kind = ExecutionKind::parse(&exec_kind_str).unwrap_or_default();
    let agent_traits: Option<(String,)> = sqlx::query_as("SELECT traits FROM agents WHERE id = ?")
        .bind(&agent_id)
        .fetch_optional(&state.pool)
        .await?;
    let agent_traits = agent_traits.map(|(t,)| t).unwrap_or_default();

    let ctx = SessionContext {
        state: state.clone(),
        session_id: session_id.to_string(),
        task_id: task_id.clone(),
        company_id: company_id.clone(),
        agent_id: agent_id.clone(),
        persona: load_persona(state, &agent_id).await,
        worktree_dir: PathBuf::from(&workspace_path),
        title,
        description,
        agent_traits,
        exec_kind,
    };

    // A session that no longer holds its task, or whose worktree is gone,
    // cannot be resumed: fail it, and release the task only if it was its own.
    // A task started again holds a newer run, which is the one to resume.
    //
    // A link is gone too: the cage grants it nothing (ADR-0053), so a resume
    // there could only fail, later and with a worse sentence.
    let (owned, _) = owns(&mut *state.pool.acquire().await?, &task_id, session_id).await?;
    let left = left_in_data_dir(&state.config, &ctx.worktree_dir);
    if !owned || left || !files::is_own_dir(&ctx.worktree_dir) {
        let error = if !owned {
            crate::i18n::run_not_resumed(&crate::i18n::company_language(state, &company_id).await)
        } else if left {
            crate::i18n::run_left_in_data_dir_resume(
                &crate::i18n::company_language(state, &company_id).await,
                &ctx.worktree_dir.display().to_string(),
            )
        } else {
            "cannot resume: worktree is missing or has been replaced".to_string()
        };
        let release = owned;
        finalize(&ctx, Outcome::Infra { error, release }).await?;
        return Ok(());
    }

    let mut tx = state.write_tx().await?;
    sqlx::query(
        "UPDATE agent_task_sessions SET status = 'running', resumed_count = resumed_count + 1 WHERE id = ?",
    )
    .bind(session_id)
    .execute(&mut *tx)
    .await?;
    audit::append(
        &mut tx,
        Some(&company_id),
        Some(&task_id),
        event_kind::SESSION_RESUMED,
        &json!({ "session_id": session_id, "agent_id": agent_id }),
    )
    .await?;
    tx.commit().await?;
    state.notify(&company_id);

    register(state, session_id);
    tokio::spawn(async move {
        run_session(ctx, Mode::Resume).await;
    });
    Ok(())
}

fn register(state: &AppState, session_id: &str) {
    if let Ok(mut running) = state.running.lock() {
        running.insert(session_id.to_string());
    }
}

fn deregister(state: &AppState, session_id: &str) {
    if let Ok(mut running) = state.running.lock() {
        running.remove(session_id);
    }
}

pub(crate) struct SessionContext {
    state: AppState,
    session_id: String,
    task_id: String,
    company_id: String,
    agent_id: String,
    /// Who is doing the work (ADR-0005). `None` only if the agent row vanished.
    persona: Option<Persona>,
    /// The agent's cwd: a git worktree for `code`, a scratch dir for `knowledge`.
    worktree_dir: PathBuf,
    title: String,
    description: String,
    agent_traits: String,
    exec_kind: ExecutionKind,
}

pub(crate) struct CloneSpec {
    repo_cwd: PathBuf,
    default_ref: Option<String>,
    branch: String,
}

/// How a fresh run is prepared: `code` needs a clone of a repo (ADR-0052);
/// `knowledge` just needs an empty scratch dir (ADR-0017).
pub(crate) enum FreshSpec {
    Code(CloneSpec),
    Knowledge,
}

pub(crate) enum Mode {
    Fresh(FreshSpec),
    Resume,
}

enum Outcome {
    Success {
        output: String,
    },
    AgentFailure {
        output: String,
        exit_code: i32,
    },
    /// `partial` is what it had said by the deadline, for its handoff.
    TimedOut {
        timeout_secs: u64,
        partial: String,
    },
    Infra {
        error: String,
        release: bool,
    },
    Remediable {
        error: String,
        remedy: serde_json::Value,
    },
}

async fn run_session(ctx: SessionContext, mode: Mode) {
    let outcome = execute(&ctx, mode).await;
    // Retire the run's token (ADR-0027) **before** the run is published as
    // over. The config file is already gone — its guard dropped when
    // `run_process` returned — but the row outlives the file, and a token that
    // still resolves is still a key. Invalidating is a write rather than an
    // expiry because "the run is over" is a fact, and a clock would be a worse
    // way to learn it.
    //
    // The order is the fix, not decoration. `finalize` is what writes the
    // terminal status, so retiring afterwards left a window in which the
    // session read as finished to everyone watching while its token still
    // authenticated. Nothing in `finalize` needs the token — the agent process
    // died when `run_process` returned — so the door is shut first and the
    // announcement made second. Found by CI on macOS the first time that
    // platform ever ran the suite; the window was always there and the loser of
    // the race was simply never observed.
    //
    // Unconditional: it runs for a completed, failed, timed-out or abandoned
    // run alike, and costs nothing when there was never a token.
    let _ = sqlx::query("UPDATE agent_task_sessions SET mcp_token = NULL WHERE id = ?")
        .bind(&ctx.session_id)
        .execute(&ctx.state.pool)
        .await;
    if let Err(e) = finalize(&ctx, outcome).await {
        eprintln!("session {}: failed to finalize: {e}", ctx.session_id);
    }
    deregister(&ctx.state, &ctx.session_id);
}

async fn execute(ctx: &SessionContext, mode: Mode) -> Outcome {
    let resume = matches!(mode, Mode::Resume);
    if let Mode::Fresh(fresh) = &mode {
        let prep = match fresh {
            FreshSpec::Code(spec) => prepare_clone(ctx, spec).await,
            FreshSpec::Knowledge => prepare_scratch(ctx).await,
        };
        if let Err(e) = prep {
            return Outcome::Infra {
                error: e.to_string(),
                release: false,
            };
        }
    }
    run_process(ctx, resume).await
}

/// Prepare a `knowledge` run: an empty scratch dir, no git. The session goes
/// `running` with no `base_sha` — there is no diff base (ADR-0017).
async fn prepare_scratch(ctx: &SessionContext) -> Result<(), RunnerError> {
    tokio::fs::create_dir_all(&ctx.worktree_dir)
        .await
        .map_err(|e| RunnerError::Invalid(format!("cannot create scratch dir: {e}")))?;
    place_inputs(ctx).await;
    sqlx::query("UPDATE agent_task_sessions SET status = 'running', started_at = ? WHERE id = ?")
        .bind(now())
        .bind(&ctx.session_id)
        .execute(&ctx.state.pool)
        .await?;
    Ok(())
}

/// Keep Overmind's own directories out of the run's diff.
///
/// The clone's own `info/exclude` (ADR-0052), asked of git rather than
/// spelled: in the worktrees runs used before, `.git` was a *file*, and writing
/// to `<worktree>/.git/info/exclude` silently did nothing until a test caught
/// it. Run before the agent has the clone, so the path is still the server's.
///
/// Best-effort: without it the worst case is a report showing up in a diff.
async fn exclude_from_git(worktree: &Path) {
    let Ok(path) = git(worktree, &["rev-parse", "--git-path", "info/exclude"]).await else {
        return;
    };
    // The path is relative to the worktree unless git returns an absolute one.
    let path = if Path::new(&path).is_absolute() {
        PathBuf::from(path)
    } else {
        worktree.join(path)
    };
    if let Some(parent) = path.parent() {
        let _ = tokio::fs::create_dir_all(parent).await;
    }
    let _ = tokio::fs::write(&path, format!("/{DELIVERABLES_DIR}/\n/{INPUTS_DIR}/\n")).await;
}

/// A `code` run's own repository (ADR-0052): a clone of the operator's, with
/// the run's branch checked out where the workspace says work starts.
///
/// Every git here runs as the server over state that is still the server's:
/// the operator's repository, which no cage grants, and a run dir made a
/// moment ago, before the agent has had it. Clones of one repository do not
/// race each other the way `git worktree add` did inside `.git/worktrees/`,
/// so nothing here takes a lock.
async fn prepare_clone(ctx: &SessionContext, spec: &CloneSpec) -> Result<(), RunnerError> {
    if let Some(parent) = ctx.worktree_dir.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| RunnerError::Git(format!("cannot create the run dir: {e}")))?;
    }
    let repo = &spec.repo_cwd;
    // Resolved in the operator's repository, where every ref the workspace
    // can name exists; a clone's own branches are not the same set.
    let start = format!(
        "{}^{{commit}}",
        spec.default_ref.as_deref().unwrap_or("HEAD")
    );
    let base_sha = git(repo, &["rev-parse", "--verify", "--end-of-options", &start]).await?;
    let common = operator_git_dir(repo).await?;
    let run_dir = ctx.worktree_dir.to_string_lossy().into_owned();
    // In the image the server is root and the repository is the owner's, so
    // git wants it declared safe -- and a local clone asks in an `upload-pack`
    // whose environment git clears of every `-c`. Only global config reaches
    // it (measured on the image's git 2.39), so the clone gets a global config
    // of its own that says this one thing.
    let safe = SafeDirectoryConfig::write(&ctx.state.config, &ctx.session_id, &common)?;
    // No hardlinks: an object shared by inode is the operator's file, and in
    // the agent's hands it could be rewritten (ADR-0052, rejected options).
    let clone = clone_command(repo, &common, &run_dir, &safe.path);
    let cloned = run_git(clone, None).await;
    drop(safe);
    cloned?;
    git(
        &ctx.worktree_dir,
        &["checkout", "--quiet", "-b", &spec.branch, &base_sha],
    )
    .await?;
    // Nothing in the run dir names the operator's path.
    git(&ctx.worktree_dir, &["remote", "remove", "origin"]).await?;
    // A code run can also hand back documents (M17): `deliverables/` is
    // collected as artifacts and kept out of git, so one run can produce a
    // diff *and* a report without either polluting the other. Same for the
    // files the human attached — they are input, not a change.
    let _ = tokio::fs::create_dir_all(ctx.worktree_dir.join(DELIVERABLES_DIR)).await;
    exclude_from_git(&ctx.worktree_dir).await;
    place_inputs(ctx).await;
    sqlx::query(
        "UPDATE agent_task_sessions SET status = 'running', base_sha = ?, repo_git_dir = ?, started_at = ? WHERE id = ?",
    )
    .bind(&base_sha)
    .bind(&common)
    .bind(now())
    .bind(&ctx.session_id)
    .execute(&ctx.state.pool)
    .await?;
    Ok(())
}

/// The clone a run works in, taken with `global_config` as git's global config.
fn clone_command(repo: &Path, common: &str, run_dir: &str, global_config: &Path) -> Command {
    let mut clone = server_git(global_config);
    clone
        .arg("-c")
        .arg(format!("safe.directory={}", repo.display()))
        .args(["clone", "--quiet", "--no-hardlinks", "--no-checkout"])
        .arg(common)
        .arg(run_dir)
        .current_dir(repo);
    clone
}

/// A git config file declaring one directory safe, gone when this drops.
///
/// The server's own, under the data dir at `0700`/`0600`: no cage reaches it,
/// so no agent can add a line between its writing and the clone that reads it.
struct SafeDirectoryConfig {
    path: PathBuf,
}

impl SafeDirectoryConfig {
    fn write(config: &crate::db::Config, session_id: &str, dir: &str) -> Result<Self, RunnerError> {
        // A quoted git config value: backslash and quote escaped. A newline
        // cannot be written as one value at all, so that path is refused.
        if dir.contains('\n') {
            return Err(RunnerError::Git(
                "the repository's path contains a newline".into(),
            ));
        }
        let value = dir.replace('\\', "\\\\").replace('"', "\\\"");
        let shelf = config.data_dir.join("git");
        crate::sandbox::mkdir_mode(&shelf, 0o700)
            .map_err(|e| RunnerError::Git(format!("cannot make the git config dir: {e}")))?;
        let path = shelf.join(format!("safe-{session_id}.gitconfig"));
        let _ = std::fs::remove_file(&path);
        let mut file = {
            use std::os::unix::fs::OpenOptionsExt;
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&path)
                .map_err(|e| RunnerError::Git(format!("cannot write a git config: {e}")))?
        };
        use std::io::Write;
        file.write_all(format!("[safe]\n\tdirectory = \"{value}\"\n").as_bytes())
            .map_err(|e| RunnerError::Git(format!("cannot write a git config: {e}")))?;
        Ok(Self { path })
    }
}

impl Drop for SafeDirectoryConfig {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// The operator's repository's git dir: what a run is cloned from, and where
/// a session from before ADR-0052 kept its worktree. The git dir, not the
/// working tree: a workspace may be a subdirectory of its repository, or a
/// linked worktree, and `clone` takes neither.
async fn operator_git_dir(repo: &Path) -> Result<String, RunnerError> {
    git(
        repo,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )
    .await
}

/// A per-run MCP config file, and the token it carries, both gone when this
/// drops (ADR-0027).
///
/// The deletion is a `Drop` and not a line at the end of the happy path on
/// purpose: ADR-0015 called this out as learned the hard way, and a run can end
/// by completing, failing, timing out, or being torn down when the server
/// stops. A file holding a live bearer token that outlives its run is a key
/// left in a door.
///
/// It lives in the system temp dir rather than the run directory: for a `code`
/// task the run directory is a git worktree, and a token file there is one
/// `git add -A` away from being committed.
pub(crate) struct AgentMcpConfig {
    pub(crate) path: PathBuf,
    /// The run's memory token -- `None` when the file carries only granted
    /// tools (memory off, or a conversational turn, which has no session).
    pub(crate) token: Option<String>,
}

impl AgentMcpConfig {
    /// The file for a conversational turn (ADR-0036): granted tools only, no
    /// memory endpoint -- a turn has no session and therefore no token. `None`
    /// when the agent holds no tools, so a turn that needs nothing gets
    /// exactly what it got before.
    pub(crate) fn write_for_turn(state: &AppState, id: &str, tools: &[String]) -> Option<Self> {
        Self::write_with(state, id, tools, false)
    }

    fn write_with(state: &AppState, id: &str, tools: &[String], with_memory: bool) -> Option<Self> {
        let memory = with_memory && state.memory.is_enabled();
        let mut servers = serde_json::Map::new();
        // Granted tools (ADR-0036): the operator declared them, the company
        // granted them to this agent, and nothing else gets in -- the CLI
        // runs with --strict-mcp-config over exactly this file.
        for name in tools {
            if let Some(def) = state.config.agent_tools.servers.get(name) {
                servers.insert(name.clone(), def.clone());
            }
        }
        let mut token = None;
        if memory {
            // v4, not the v7 used for ids elsewhere: v7 encodes its creation
            // time in the leading bits, and a secret should not tell you when
            // it was minted. The entropy of v7 would have been sufficient;
            // being predictable in *any* dimension is not a property to hand
            // a token.
            let t = uuid::Uuid::new_v4().to_string();
            servers.insert(
                "overmind".into(),
                json!({
                    "type": "http",
                    "url": format!("{}/mcp", state.config.self_url.trim_end_matches('/')),
                    "headers": { "Authorization": format!("Bearer {t}") }
                }),
            );
            token = Some(t);
        }
        if servers.is_empty() {
            return None;
        }
        let path = std::env::temp_dir().join(format!("overmind-mcp-{id}.json"));
        let body = json!({ "mcpServers": servers });
        std::fs::write(&path, body.to_string()).ok()?;
        // Before anyone can read it: the token is the run's identity.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
        }
        Some(Self { path, token })
    }

    /// The file for a task run: the memory endpoint (ADR-0027) plus the
    /// agent's granted tools (ADR-0036). `None` when there is neither -- the
    /// agent then gets no MCP config at all, which is the same graceful
    /// degradation as an empty `OVERMIND_MEMORY_CONTEXT` (ADR-0003, rule 6).
    fn write(state: &AppState, session_id: &str, tools: &[String]) -> Option<Self> {
        Self::write_with(state, session_id, tools, true)
    }
}

impl Drop for AgentMcpConfig {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

async fn run_process(ctx: &SessionContext, resume: bool) -> Outcome {
    let cage = crate::sandbox::Cage::new(&ctx.worktree_dir);
    // One confinement for the whole run, read twice: how much rope the adapter
    // gets and what actually confines it must be the same answer, and asking
    // twice let them differ (ADR-0023).
    let held = crate::sandbox::confinement(&ctx.state.config, &cage);
    // Once caged, always caged: a resume without a cage does not make what an
    // earlier run planted safe to read uncaged (ADR-0052). A failed write
    // leaves it unknown, which reads as caged. A session starts at 0, so NULL
    // means only "from before the column" -- and stays caged on a resume. Written first, so a run that
    // fails at the hand-over below is not left unknown either.
    let _ = sqlx::query(
        "UPDATE agent_task_sessions SET caged = MAX(COALESCE(caged, 1), ?) WHERE id = ?",
    )
    .bind(i64::from(held.is_real()))
    .bind(&ctx.session_id)
    .execute(&ctx.state.pool)
    .await;
    // The agent's own door to memory (ADR-0027). Held for the whole run: when
    // this binding drops, the file goes and the token stops working.
    let mcp = AgentMcpConfig::write(&ctx.state, &ctx.session_id, &trait_tools(&ctx.agent_traits));
    if let Some(token) = mcp.as_ref().and_then(|m| m.token.as_ref()) {
        let _ = sqlx::query("UPDATE agent_task_sessions SET mcp_token = ? WHERE id = ?")
            .bind(token)
            .bind(&ctx.session_id)
            .execute(&ctx.state.pool)
            .await;
    }
    // Where the agent runs as its own uid (ADR-0029), everything the server
    // just built for this run belongs to the server until it is handed over:
    // the run directory with its inputs, and the token file — that one by
    // itself, never the directory holding every run's token.
    //
    // Loudly, because a run that cannot write its own directory produces
    // nothing, and "produced nothing" arriving as success is the defect this
    // milestone exists to end.
    if let Err(e) = crate::sandbox::hand_over(&ctx.state.config, &ctx.worktree_dir).await {
        return Outcome::Infra {
            error: format!("cannot hand the run directory to the agent: {e}"),
            release: false,
        };
    }
    if let Some(m) = &mcp
        && let Err(e) = crate::sandbox::hand_over(&ctx.state.config, &m.path).await
    {
        return Outcome::Infra {
            error: format!("cannot hand the agent its memory credentials: {e}"),
            release: false,
        };
    }
    // What is left under the agent's cap, this run's own reservation excluded —
    // it reserved at checkout, and counting that against itself would hand the
    // adapter a ceiling of nothing (ADR-0030).
    let ceiling = {
        let cap = trait_budget_cents(&ctx.agent_traits);
        match ctx.state.pool.acquire().await {
            Ok(mut conn) => crate::governance::headroom_cents(
                &mut conn,
                &ctx.agent_id,
                cap,
                Some(&ctx.session_id),
            )
            .await
            .unwrap_or(None),
            // A ceiling we cannot compute is one we do not impose. The gate
            // already let this run start, and inventing a limit from a failed
            // query would stop work for a reason nobody could explain.
            Err(_) => None,
        }
    };
    let model = trait_model(&ctx.agent_traits);
    let provider = crate::provider::for_model(&model);
    let agent_cmd = agent_command(
        &ctx.state,
        provider,
        held.is_real(),
        mcp.as_ref().map(|m| m.path.as_path()),
        ceiling,
    );
    // Load what *this company* remembers about this kind of work, and put it
    // in front of the agent (and in an env var). A no-op when memory is off.
    let memory_context = ctx
        .state
        .memory_for(&ctx.company_id)
        .await
        .get_context(
            &ctx.worktree_dir.to_string_lossy(),
            &format!("{}\n{}", ctx.title, ctx.description),
        )
        .await;
    let memory_block = memory_context
        .as_deref()
        .map(|m| {
            format!(
                "\n\nWhat the organization remembers (use it, don't repeat past mistakes):\n{m}"
            )
        })
        .unwrap_or_default();

    // Calls this agent sat in on are settled — it works from them (ADR-0020).
    let decisions_block = crate::meeting::decisions_block(&ctx.state, &ctx.agent_id).await;
    // The company's language (M16): what the agent writes must match the UI.
    let language =
        crate::i18n::prompt_line(&crate::i18n::company_language(&ctx.state, &ctx.company_id).await);

    // How the agent is expected to deliver, per execution kind (ADR-0017).
    //
    // Both kinds may hand back files of any type (M17). We say what the file
    // is and where to put it; we do not tell it what to write it *with* — the
    // adapter has its own tools, and constraining the format here would make
    // "produce a chart" impossible for no reason.
    let deliver = match ctx.exec_kind {
        ExecutionKind::Code => {
            "Work in the current directory. When done, leave the changes uncommitted. \
             Anything that is NOT a code change — a report, a chart, a generated file, a \
             standalone snippet — goes in the `deliverables/` directory instead: it is kept out \
             of git and handed back alongside your diff. Any file type is fine."
        }
        ExecutionKind::Knowledge => {
            "Write your deliverable as files in the current directory — Markdown for prose \
             (e.g. ARTIFACT.md), but any format the work calls for: CSV or JSON for data, an \
             image for a chart, a source file for code, a PDF if you can produce one. \
             Subdirectories are kept, so organise them if there is more than one. Do not use git."
        }
    };

    // What the human handed the agent (M17). Named with type and size so it
    // can decide what is worth opening before it opens anything.
    let inputs = task_inputs(&ctx.state, &ctx.task_id).await;
    let inputs_block = if inputs.is_empty() {
        String::new()
    } else {
        let list = inputs
            .iter()
            .map(|(name, mime, size, _)| {
                format!(
                    "- {INPUTS_DIR}/{} ({mime}, {})",
                    files::safe_name(name),
                    files::human_size(*size as u64)
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        format!(
            "\n\nFiles provided with this task, already in your working directory:\n{list}\nOpen the ones that matter. If one is in a format you cannot read directly, say so in your output rather than guessing at its contents."
        )
    };
    // Collaboration is expected: an agent that hits a call it should not make
    // alone asks for a meeting instead of guessing (ADR-0020). Nothing happens
    // until the human approves, so this is cheap to ask for and safe to ignore.
    let meeting_hint = "\n\nIf finishing this needs a decision you should not take alone — it affects teammates' work, or you are blocked on a call above your role — write a file named MEETING_REQUEST.json in this directory: {\"topic\": \"...\", \"reason\": \"why the room is needed\", \"participants\": [\"<teammate name>\"], \"turn_cap\": 6}. It reaches the human for approval; do not wait for it, finish what you can.\nAsk sparingly: you may have only ONE request waiting on the human at a time, and every request costs them an interruption. If you can take the call yourself, take it.";
    // Who is doing the work (ADR-0005 / M14). Without this the prompt is
    // role-blind: every agent gets identical instructions for the same task.
    let company = ctx.state.company_descriptor(&ctx.company_id).await;
    let persona_block = ctx
        .persona
        .as_ref()
        .map(|p| format!("{}\n\n", p.block(&company)))
        .unwrap_or_default();

    // Two numbers per bound (ADR-0050 §4): the run is told the advertised one
    // and asked to hand off before it; the enforced one -- the timeout, the
    // ceiling handed to the adapter -- fires only if the wind-down misbehaves.
    let bounds_block = advertised_bounds(
        ctx.state.config.session_timeout_secs,
        ceiling.filter(|c| *c > 0),
        ctx.exec_kind,
    );
    let previous_block = previous_handoff(&ctx.state, &ctx.task_id, &ctx.session_id).await;

    let prompt = if resume {
        format!(
            "{persona_block}You are resuming interrupted work on the task \"{}\".\n\n{}{}{}{inputs_block}{previous_block}\n\nThe current directory may contain partial work from the interrupted run — inspect it first, then finish the task. {deliver}{bounds_block}{meeting_hint}{language}",
            ctx.title, ctx.description, memory_block, decisions_block
        )
    } else {
        format!(
            "{persona_block}You are working on the task \"{}\".\n\n{}{}{}{inputs_block}{previous_block}\n\n{deliver}{bounds_block}{meeting_hint}{language}",
            ctx.title, ctx.description, memory_block, decisions_block
        )
    };

    let adapter_session_id: Option<String> = if resume {
        sqlx::query_as::<_, (Option<String>,)>(
            "SELECT adapter_session_id FROM agent_task_sessions WHERE id = ?",
        )
        .bind(&ctx.session_id)
        .fetch_optional(&ctx.state.pool)
        .await
        .ok()
        .flatten()
        .and_then(|(s,)| s)
    } else {
        None
    };

    // Who pays for this run is decided now, once (ADR-0051): a switch of
    // account while it runs takes effect at the next spawn, and the session
    // records the one it was given so its cost event can say so truthfully.
    let creds = match crate::accounts::for_spawn(&ctx.state, provider).await {
        Ok(c) => c,
        Err(crate::accounts::AccountError::NoActiveAccount(vendor)) => {
            let (error, remedy) =
                crate::accounts::no_payer(&ctx.state, &ctx.company_id, &vendor).await;
            return Outcome::Remediable { error, remedy };
        }
        Err(e) => {
            return Outcome::Infra {
                error: format!("the active account cannot be read: {e}"),
                release: false,
            };
        }
    };
    if let Err(e) = sqlx::query("UPDATE agent_task_sessions SET account_id = ? WHERE id = ?")
        .bind(&creds.account_id)
        .bind(&ctx.session_id)
        .execute(&ctx.state.pool)
        .await
    {
        return Outcome::Infra {
            error: format!("cannot record which account pays for this run: {e}"),
            release: false,
        };
    }

    // Caged: the agent may write its own run directory and nothing else
    // (ADR-0023). `~/.ssh`, the browser profile and Overmind's own database
    // are unreachable from in there.
    let mut cmd = crate::sandbox::command(&ctx.state.config, &held, &creds, &agent_cmd);
    for (k, v) in crate::sandbox::git_isolation() {
        cmd.env(k, v);
    }
    cmd.current_dir(&ctx.worktree_dir)
        .env("OVERMIND_TASK_PROMPT", &prompt)
        .env("OVERMIND_TASK_TITLE", &ctx.title)
        .env("OVERMIND_TASK_DESCRIPTION", &ctx.description)
        .env("OVERMIND_AGENT_TRAITS", &ctx.agent_traits)
        .env("OVERMIND_AGENT_MODEL", trait_model(&ctx.agent_traits))
        .env(
            "OVERMIND_REASONING_EFFORT",
            trait_reasoning_effort(&ctx.agent_traits).unwrap_or_default(),
        )
        .env(
            "OVERMIND_MEMORY_CONTEXT",
            memory_context.as_deref().unwrap_or(""),
        )
        // Nothing is piped in, and the server's own stdin is not the agent's to
        // inherit — under a daemon it never reaches EOF and the CLI waits on it.
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if let Some(sid) = &adapter_session_id {
        cmd.env("OVERMIND_RESUME_SESSION_ID", sid);
    }

    let child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            return Outcome::Infra {
                error: format!("failed to spawn agent: {e}"),
                release: false,
            };
        }
    };

    let timeout_secs = ctx.state.config.session_timeout_secs;
    // Drained line by line so the run narrates itself while it happens
    // (ADR-0039); the narration is cleared with the run, however it ends.
    let drained = drain_narrating(&ctx.state, &ctx.session_id, child, timeout_secs, provider).await;
    ctx.state.clear_activity(&ctx.session_id);
    match drained {
        Ok(out) if out.timed_out => {
            // Kept the way a finished run's is: stderr is often where a stuck
            // adapter explained itself.
            let mut partial = out.stdout;
            if !out.stderr.trim().is_empty() {
                partial.push_str("\n--- stderr ---\n");
                partial.push_str(out.stderr.trim());
            }
            Outcome::TimedOut {
                timeout_secs,
                partial,
            }
        }
        Err(e) => Outcome::Infra {
            error: format!("failed to read agent output: {e}"),
            release: false,
        },
        Ok(out) => {
            let mut output = out.stdout;
            let stderr = out.stderr;
            if !stderr.trim().is_empty() {
                output.push_str("\n--- stderr ---\n");
                output.push_str(stderr.trim());
            }
            // What the run learned about the plan on its way past (ADR-0030).
            // Read from success and failure alike: a run that was *refused* for
            // running out is exactly the one whose report matters most.
            if let Some(window) = provider.plan_window(&output) {
                ctx.state.set_plan_window(window);
            }
            let exit_code = out.status.code().unwrap_or(-1);
            if exit_code == 0 {
                Outcome::Success { output }
            } else {
                Outcome::AgentFailure { output, exit_code }
            }
        }
    }
}

/// Whether the run `session_id` still holds its task, with the status it
/// found. The checkout records the run on the task; a move by hand, and the
/// run's own applied end, let go of it. Status and timestamps alone cannot
/// say it: a task blocked and put back in progress by hand is `in_progress`
/// again with no new session (plan 2026-11-01, the task knows its run).
/// The one place the rule is written: `finalize` and `resume_session` ask it.
async fn owns(
    conn: &mut sqlx::sqlite::SqliteConnection,
    task_id: &str,
    session_id: &str,
) -> Result<(bool, String), sqlx::Error> {
    let (owned, status): (bool, String) = sqlx::query_as(
        "SELECT status = 'in_progress' AND run_session_id IS ?, status FROM tasks WHERE id = ?",
    )
    .bind(session_id)
    .bind(task_id)
    .fetch_one(conn)
    .await?;
    Ok((owned, status))
}

async fn finalize(ctx: &SessionContext, outcome: Outcome) -> Result<(), RunnerError> {
    let model = trait_model(&ctx.agent_traits);
    let provider = crate::provider::for_model(&model);
    struct Final {
        session_status: &'static str,
        output: String,
        exit_code: Option<i32>,
        last_error: Option<String>,
        /// `Some(status)` moves the task; release additionally clears the assignee.
        task_to: &'static str,
        release: bool,
        /// The class of a failure, as data, for the attempts cap (ADR-0050).
        cause: Option<&'static str>,
        /// Stopped short of done: the run owes a handoff (ADR-0050 §4).
        bound: Option<crate::i18n::Stop>,
        remedy: Option<serde_json::Value>,
    }
    // A run that did what its prompt asks when it will not finish in time --
    // stopped, wrote its handoff, exited cleanly -- is not finished work: the
    // task goes back to the queue with the handoff, not to review with a note
    // about what is pending filed as the deliverable.
    let handed_off = matches!(outcome, Outcome::Success { .. })
        && read_own_handoff(&ctx.worktree_dir, ctx.exec_kind)
            .await
            .is_some();
    let f = match outcome {
        Outcome::Success { output } if handed_off => Final {
            session_status: "completed",
            output,
            exit_code: Some(0),
            last_error: None,
            task_to: "todo",
            release: true,
            cause: None,
            bound: Some(crate::i18n::Stop::HandedOff),
            remedy: None,
        },
        Outcome::Success { output } => Final {
            session_status: "completed",
            output,
            exit_code: Some(0),
            last_error: None,
            task_to: "in_review",
            release: false,
            cause: None,
            bound: None,
            remedy: None,
        },
        Outcome::AgentFailure { output, exit_code } => Final {
            session_status: "failed",
            last_error: Some(
                provider
                    .failure(&output)
                    .unwrap_or_else(|| format!("agent exited with code {exit_code}")),
            ),
            bound: provider
                .stopped_at_bound(&output)
                .then_some(crate::i18n::Stop::Ceiling),
            output,
            exit_code: Some(exit_code),
            task_to: "blocked",
            release: false,
            cause: Some("agent_failure"),
            remedy: None,
        },
        Outcome::TimedOut {
            timeout_secs,
            partial,
        } => Final {
            session_status: "failed",
            // What it had said by then: the session keeps it, and so does the
            // handoff below.
            output: partial,
            exit_code: None,
            last_error: Some(format!("session timed out after {timeout_secs}s")),
            task_to: "todo",
            release: true,
            cause: Some("timed_out"),
            bound: Some(crate::i18n::Stop::TimedOut(timeout_secs)),
            remedy: None,
        },
        Outcome::Infra { error, release } => Final {
            session_status: "failed",
            output: String::new(),
            exit_code: None,
            last_error: Some(error),
            task_to: if release { "todo" } else { "blocked" },
            release,
            cause: Some("infra"),
            bound: None,
            remedy: None,
        },
        Outcome::Remediable { error, remedy } => Final {
            session_status: "failed",
            output: String::new(),
            exit_code: None,
            last_error: Some(error),
            task_to: "todo",
            release: true,
            cause: None,
            bound: None,
            remedy: Some(remedy),
        },
    };

    // Composed before the write lock: it runs git and walks the run dir, and
    // every other writer on the server would wait on that.
    let handoff = match &f.bound {
        Some(stop) => Some(handoff_text(ctx, stop, &f.output).await),
        None => None,
    };
    // What the run committed goes back to the operator's repository, also
    // before the lock (ADR-0052). Whatever the outcome: a failed run's commits
    // are its work too. Never a failed run for it -- a failure is a line on the
    // session and an event on the chain.
    let returned: Option<Result<String, String>> = match ctx.exec_kind {
        ExecutionKind::Code => match bring_back(ctx).await {
            Ok(Some(tip)) => Some(Ok(tip)),
            Ok(None) => None,
            Err(e) => {
                eprintln!("session {}: branch not brought back: {e}", ctx.session_id);
                Some(Err(e.to_string()))
            }
        },
        ExecutionKind::Knowledge => None,
    };
    let not_returned = match &returned {
        Some(Err(_)) => Some(crate::i18n::branch_not_returned(
            &crate::i18n::company_language(&ctx.state, &ctx.company_id).await,
        )),
        _ => None,
    };

    let mut tx = ctx.state.write_tx().await?;

    // What the run produced, besides (or instead of) a diff — M17.
    //
    // A knowledge run's deliverable is everything it wrote; a code run's is the
    // diff, plus anything it deliberately put in `deliverables/`. Either way
    // the bytes are copied somewhere durable first: the worktree is torn down,
    // and an artifact that points into a deleted directory is not an artifact.
    //
    // Best-effort throughout: the session is already recorded, and a file that
    // cannot be read must not undo that.
    let delivered: usize = if f.session_status == "completed" {
        let (root, inline_root) = match ctx.exec_kind {
            ExecutionKind::Knowledge => (ctx.worktree_dir.clone(), true),
            ExecutionKind::Code => (ctx.worktree_dir.join(DELIVERABLES_DIR), false),
        };
        let store = ctx
            .state
            .config
            .data_dir
            .join("artifacts")
            .join(&ctx.session_id);
        let mut n = 0usize;
        // A run dir that is a link delivers nothing of its own. What the run
        // said still reaches the drawer, below.
        let collected = if files::is_own_dir(&ctx.worktree_dir) {
            files::collect_files(&root, MAX_ARTIFACTS).await
        } else {
            Vec::new()
        };
        for (rel, size) in collected {
            let rel_str = files::safe_relative(&rel);
            // Control files and the inputs we placed are not deliverables.
            if rel_str.is_empty()
                || rel_str == MEETING_REQUEST_FILE
                // A handoff is the next attempt's, not a deliverable.
                || (f.bound.is_some() && rel_str == HANDOFF_FILE)
                || rel_str.starts_with(&format!("{INPUTS_DIR}/"))
                || (inline_root && rel_str.starts_with(&format!("{DELIVERABLES_DIR}/")))
            {
                continue;
            }
            let mime = files::mime_for(&rel_str);
            // Text small enough to read stays inline, so the drawer can show it
            // without a second request; everything else is served from disk.
            let content = if files::is_texty(mime) && size <= MAX_INLINE_BYTES {
                tokio::fs::read_to_string(root.join(&rel)).await.ok()
            } else {
                None
            };
            let stored = store.join(&rel_str);
            let copied = async {
                tokio::fs::create_dir_all(stored.parent()?).await.ok()?;
                tokio::fs::copy(root.join(&rel), &stored).await.ok()
            }
            .await
            .is_some();
            if !copied && content.is_none() {
                continue; // nothing survives of this one; do not record a lie
            }
            sqlx::query(
                "INSERT INTO task_artifacts
                 (id, task_id, session_id, kind, title, mime, content, file_path, size_bytes, relative_path, created_at)
                 VALUES (?, ?, ?, 'document', ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(uuid::Uuid::now_v7().to_string())
            .bind(&ctx.task_id)
            .bind(&ctx.session_id)
            .bind(&rel_str)
            .bind(mime)
            .bind(&content)
            .bind(copied.then(|| stored.to_string_lossy().into_owned()))
            .bind(size as i64)
            .bind(&rel_str)
            .bind(now())
            .execute(&mut *tx)
            .await?;
            audit::append(
                &mut tx,
                Some(&ctx.company_id),
                Some(&ctx.task_id),
                event_kind::ARTIFACT_CREATED,
                &json!({ "session_id": ctx.session_id, "title": rel_str, "mime": mime, "size_bytes": size }),
            )
            .await?;
            n += 1;
        }
        // A knowledge run must leave something in the drawer even when the
        // agent wrote no file — the raw output is better than an empty panel.
        // A code run that produced only a diff is complete without one.
        if n == 0 && ctx.exec_kind == ExecutionKind::Knowledge {
            sqlx::query(
                "INSERT INTO task_artifacts
                 (id, task_id, session_id, kind, title, mime, content, file_path, size_bytes, relative_path, created_at)
                 VALUES (?, ?, ?, 'document', 'Run output', 'text/plain', ?, NULL, ?, NULL, ?)",
            )
            .bind(uuid::Uuid::now_v7().to_string())
            .bind(&ctx.task_id)
            .bind(&ctx.session_id)
            .bind(&f.output)
            .bind(f.output.len() as i64)
            .bind(now())
            .execute(&mut *tx)
            .await?;
            audit::append(
                &mut tx,
                Some(&ctx.company_id),
                Some(&ctx.task_id),
                event_kind::ARTIFACT_CREATED,
                &json!({ "session_id": ctx.session_id, "title": "Run output" }),
            )
            .await?;
        }
        n
    } else {
        0
    };

    // A run stopped at a bound leaves an account of itself (ADR-0050 §4): its
    // own HANDOFF.md if it wrote one before the bound, else one Overmind
    // composes from what it left behind. An artifact of the task, so the
    // drawer shows it and the next attempt is handed it.
    if let Some(text) = &handoff {
        sqlx::query(
            "INSERT INTO task_artifacts
             (id, task_id, session_id, kind, title, mime, content, file_path, size_bytes, relative_path, created_at)
             VALUES (?, ?, ?, 'handoff', 'Handoff', 'text/markdown', ?, NULL, ?, NULL, ?)",
        )
        .bind(uuid::Uuid::now_v7().to_string())
        .bind(&ctx.task_id)
        .bind(&ctx.session_id)
        .bind(text.as_str())
        .bind(text.len() as i64)
        .bind(now())
        .execute(&mut *tx)
        .await?;
        audit::append(
            &mut tx,
            Some(&ctx.company_id),
            Some(&ctx.task_id),
            event_kind::ARTIFACT_CREATED,
            &json!({ "session_id": ctx.session_id, "title": "Handoff", "kind": "handoff" }),
        )
        .await?;
    }

    // A knowledge run's deliverable **is** what it wrote, so one that wrote
    // nothing delivered nothing — however cleanly the adapter exited. Until now
    // that was filed `in_review`, with the adapter's own transcript standing in
    // for a document.
    //
    // Measured in the container on 2026-08-15, which is where it matters most
    // because the cage does not reach there yet: session `completed`, exit 0,
    // scratch directory empty, and the only thing in the drawer the `Run
    // output` fallback — a person invited to review `ttft_ms` and
    // `permission_denials`. The fallback stays, because an empty panel tells
    // you less than a transcript does; what stops is a run that delivered only
    // its own transcript calling itself a success.
    //
    // Code runs are excluded on purpose: their deliverable is the diff, and one
    // that deliberately changed nothing is a legitimate answer.
    // A run that handed off owes a handoff, not a deliverable.
    let empty_handed = f.session_status == "completed"
        && f.bound.is_none()
        && ctx.exec_kind == ExecutionKind::Knowledge
        && delivered == 0;
    let session_status = if empty_handed {
        "failed"
    } else {
        f.session_status
    };
    let task_to = if empty_handed { "blocked" } else { f.task_to };
    let last_error = if empty_handed {
        // What the adapter said, when it said anything: "Credit balance is too
        // low" is a better answer than any sentence written here.
        Some(provider.failure(&f.output).unwrap_or_else(|| {
            "the run wrote no file, so there is nothing to review — only the \
             adapter's own output"
                .to_string()
        }))
    } else {
        f.last_error.clone()
    };
    // On the session only: the stall and release reasons are about the run.
    let session_error = match (&last_error, not_returned) {
        (Some(e), Some(line)) => Some(format!("{e}\n{line}")),
        (e, line) => e.clone().or(line),
    };
    let cause = if empty_handed {
        Some("empty_handed")
    } else {
        f.cause
    };

    // A run moves its task only while the task is still its own. A person may
    // have cancelled it, blocked it or put it back in the queue meanwhile;
    // that decision stands, and the outcome stays on the session.
    let (applied, task_now) = owns(&mut tx, &ctx.task_id, &ctx.session_id).await?;

    // Releasing the reservation (→ 0): once the run is over, its actual cost
    // is a cost_event and counts as spent; the in-flight reservation is gone.
    sqlx::query(
        "UPDATE agent_task_sessions SET status = ?, output = ?, exit_code = ?, last_error = ?, failure_cause = ?, applied = ?, reserved_cents = 0, finished_at = ? WHERE id = ?",
    )
    .bind(session_status)
    .bind(&f.output)
    .bind(f.exit_code)
    .bind(&session_error)
    .bind(cause)
    .bind(applied)
    .bind(now())
    .bind(&ctx.session_id)
    .execute(&mut *tx)
    .await?;

    if let Some(adapter_sid) = provider.session_id(&f.output) {
        sqlx::query("UPDATE agent_task_sessions SET adapter_session_id = ? WHERE id = ?")
            .bind(&adapter_sid)
            .bind(&ctx.session_id)
            .execute(&mut *tx)
            .await?;
    }

    // The attempts cap (ADR-0050 §1): the same failure, the cap-th time since
    // a person last put the task back, is no longer bad luck. Counted on the
    // sessions themselves, never on what the agent said about them. A run that
    // did not hold its task failed on work that was no longer its own: it
    // counts toward nobody's cap.
    let stalled = match cause.filter(|_| applied) {
        Some(cause) => {
            let sessions: Vec<(String,)> = sqlx::query_as(
                "SELECT s.id FROM agent_task_sessions s JOIN tasks t ON t.id = s.task_id
                 WHERE s.task_id = ? AND s.failure_cause = ? AND s.applied = 1
                   AND s.created_at >= COALESCE(t.attempts_since, '')
                 ORDER BY s.created_at",
            )
            .bind(&ctx.task_id)
            .bind(cause)
            .fetch_all(&mut *tx)
            .await?;
            let cap = ctx.state.config.attempts_cap.max(1) as usize;
            (sessions.len() >= cap).then(|| {
                json!({
                    "cause": cause,
                    "attempts": sessions.len(),
                    "cap": cap,
                    "reason": format!(
                        "failed {} times the same way ({cause}); last: {}",
                        sessions.len(),
                        last_error.as_deref().unwrap_or("no error recorded"),
                    ),
                    "sessions": sessions.into_iter().map(|(id,)| id).collect::<Vec<_>>(),
                })
            })
        }
        _ => None,
    };

    if !applied {
        // Nothing moves: `session.finished` below says why.
    } else if let Some(packet) = &stalled {
        // Out of the queue: the scheduler never picks a stalled task, so the
        // next wakeup takes the one behind it. The assignee stays — the task
        // is stopped, not unowned (ADR-0046: no report of "nobody on it").
        sqlx::query(
            "UPDATE tasks SET status = 'stalled', run_session_id = NULL, updated_at = ? WHERE id = ?",
        )
        .bind(now())
        .bind(&ctx.task_id)
        .execute(&mut *tx)
        .await?;
        audit::append(
            &mut tx,
            Some(&ctx.company_id),
            Some(&ctx.task_id),
            event_kind::TASK_TRANSITIONED,
            &json!({ "from": "in_progress", "to": "stalled" }),
        )
        .await?;
        audit::append(
            &mut tx,
            Some(&ctx.company_id),
            Some(&ctx.task_id),
            event_kind::TASK_STALLED,
            packet,
        )
        .await?;
    } else if f.release {
        sqlx::query(
            "UPDATE tasks SET status = 'todo', assignee_agent_id = NULL, run_session_id = NULL, updated_at = ? WHERE id = ?",
        )
        .bind(now())
        .bind(&ctx.task_id)
        .execute(&mut *tx)
        .await?;
        let mut payload = json!({ "from": "in_progress", "to": "todo", "reason": last_error });
        if let Some(remedy) = &f.remedy {
            payload["remedy"] = remedy.clone();
        }
        audit::append(
            &mut tx,
            Some(&ctx.company_id),
            Some(&ctx.task_id),
            event_kind::TASK_RELEASED,
            &payload,
        )
        .await?;
    } else {
        sqlx::query(
            "UPDATE tasks SET status = ?, run_session_id = NULL, updated_at = ? WHERE id = ?",
        )
        .bind(task_to)
        .bind(now())
        .bind(&ctx.task_id)
        .execute(&mut *tx)
        .await?;
        audit::append(
            &mut tx,
            Some(&ctx.company_id),
            Some(&ctx.task_id),
            event_kind::TASK_TRANSITIONED,
            &json!({ "from": "in_progress", "to": task_to }),
        )
        .await?;
    }
    let mut finished_payload = json!({
        "session_id": ctx.session_id,
        "status": session_status,
        "exit_code": f.exit_code,
        "error": last_error,
        "applied": applied,
        "task_status": (!applied).then_some(&task_now),
    });
    if let Some(remedy) = &f.remedy {
        finished_payload["remedy"] = remedy.clone();
    }
    audit::append(
        &mut tx,
        Some(&ctx.company_id),
        Some(&ctx.task_id),
        event_kind::SESSION_FINISHED,
        &finished_payload,
    )
    .await?;
    match &returned {
        Some(Ok(tip)) => {
            audit::append(
                &mut tx,
                Some(&ctx.company_id),
                Some(&ctx.task_id),
                event_kind::BRANCH_RETURNED,
                &json!({ "session_id": ctx.session_id, "commit": tip }),
            )
            .await?;
        }
        Some(Err(reason)) => {
            audit::append(
                &mut tx,
                Some(&ctx.company_id),
                Some(&ctx.task_id),
                event_kind::BRANCH_NOT_RETURNED,
                &json!({ "session_id": ctx.session_id, "error": reason }),
            )
            .await?;
        }
        None => {}
    }

    // Cost capture: the Claude Code CLI (and our stubs) print a final JSON
    // object with total_cost_usd and usage. Missing/unparseable cost is not
    // an error — the session already carries the full output.
    let mut costed: Option<String> = None;
    if let Some(cost) = provider.cost(&f.output) {
        // The account is the one the run was spawned on, read off the session
        // rather than asked of the accounts now: it may have changed since.
        let session: Option<(String, Option<String>)> =
            sqlx::query_as("SELECT agent_id, account_id FROM agent_task_sessions WHERE id = ?")
                .bind(&ctx.session_id)
                .fetch_optional(&mut *tx)
                .await?;
        if let Some((agent_id, account_id)) = session {
            costed = Some(agent_id.clone());
            sqlx::query(
                "INSERT INTO cost_events (id, company_id, agent_id, task_id, session_id, provider, model,
                 input_tokens, cached_input_tokens, output_tokens, cost_cents, occurred_at, created_at,
                 account_id)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(uuid::Uuid::now_v7().to_string())
            .bind(&ctx.company_id)
            .bind(&agent_id)
            .bind(&ctx.task_id)
            .bind(&ctx.session_id)
            .bind(provider.id())
            .bind(&cost.model)
            .bind(cost.input_tokens)
            .bind(cost.cached_input_tokens)
            .bind(cost.output_tokens)
            .bind(cost.cost_cents)
            .bind(now())
            .bind(now())
            .bind(&account_id)
            .execute(&mut *tx)
            .await?;
        }
    }
    tx.commit().await?;
    ctx.state.notify(&ctx.company_id);
    // The spend is in the ledger: say so if what is left no longer covers the
    // next run (ADR-0050 §4). The run's own outcome does not depend on it.
    if let Some(agent_id) = &costed
        && let Err(e) = crate::governance::warn_if_low(
            &ctx.state,
            &ctx.company_id,
            agent_id,
            crate::governance::SpendKind::Task,
        )
        .await
    {
        eprintln!("budget.low for {agent_id} not checked: {e}");
    }

    // The floor moves on its own (M30, ADR-0042): a completed run releases
    // the tasks that were waiting on this one — each inherits the
    // deliverables as inputs and is offered to start by its agent's
    // autonomy. Best-effort: the session is already recorded. Not when the
    // task was moved under the run: a cancelled task releases nothing. The
    // status is the effective one: an empty-handed run is failed. And a run
    // that handed off is `completed` with its task back in the queue: the work
    // is not finished.
    let finished_the_task = session_status == "completed" && f.bound.is_none() && applied;
    if finished_the_task {
        // Spawned, not awaited: releasing a dependent starts a new session,
        // and a future that awaits its own descendants is a cycle the
        // compiler rightly refuses.
        let st = ctx.state.clone();
        let tid = ctx.task_id.clone();
        let sid = ctx.session_id.clone();
        tokio::spawn(async move {
            if let Err(e) = release_dependents(&st, &tid, &sid).await {
                eprintln!("could not release dependents of {tid}: {e}");
            }
        });
    }

    // Collaboration (ADR-0020): while working, the agent may have hit a call it
    // should not make alone and left a MEETING_REQUEST.json behind. Raising it
    // notifies the human and waits for approval — nobody meets on their own.
    // Best-effort: a malformed request never fails an otherwise done session.
    // A run that no longer held its task asks for nothing: the call it hit is
    // about work the person took back.
    //
    // Read as the handoff is (`read_own_file`): the run dir is the agent's, and
    // a link, a fifo or a device planted under this name is the agent's too.
    let request = read_own_file(
        &ctx.worktree_dir,
        None,
        MEETING_REQUEST_FILE,
        MAX_MEETING_REQUEST_CHARS,
    )
    .await;
    // Removed whatever it was, so it never lands in the diff or a resumed run.
    remove_own_file(&ctx.worktree_dir, MEETING_REQUEST_FILE).await;
    if let Some(text) = request
        && applied
    {
        match serde_json::from_str::<Value>(&text)
            .ok()
            .as_ref()
            .and_then(crate::meeting::Request::from_json)
        {
            Some(req) => {
                if let Err(e) =
                    crate::meeting::request(&ctx.state, &ctx.company_id, &ctx.agent_id, &req).await
                {
                    eprintln!(
                        "meeting requested by session {} refused: {e}",
                        ctx.session_id
                    );
                }
            }
            None if text.chars().count() >= MAX_MEETING_REQUEST_CHARS => eprintln!(
                "session {} left a {MEETING_REQUEST_FILE} too long to be one \
                 (read up to {MAX_MEETING_REQUEST_CHARS} characters)",
                ctx.session_id
            ),
            None => eprintln!(
                "session {} left an unreadable {MEETING_REQUEST_FILE}",
                ctx.session_id
            ),
        }
    }

    // Record what the organization just learned. Best-effort; never fatal.
    // Not from a run that no longer held its task: a memory of work the person
    // threw away would report as done what is not.
    if finished_the_task {
        // The task is the memory's provenance (ADR-0015 decision 3, made real
        // in ADR-0025). The tag rides along so the brain still says where this
        // came from when read outside Overmind; the link row is what the UI
        // queries.
        let task_tag = format!("task:{}", ctx.task_id);
        // Hand back the position taken at checkout (ADR-0026): the provider
        // compares what we are storing against what appeared while this run was
        // working. A run that never got one simply sends nothing.
        let watermark: Option<String> =
            sqlx::query_scalar("SELECT brain_watermark FROM agent_task_sessions WHERE id = ?")
                .bind(&ctx.session_id)
                .fetch_optional(&ctx.state.pool)
                .await
                .ok()
                .flatten();

        let stored = ctx
            .state
            .memory_for(&ctx.company_id)
            .await
            .store_memory(
                &ctx.title,
                &format!(
                    "Task \"{}\" completed by an agent.\n\n{}",
                    ctx.title, ctx.description
                ),
                &ctx.company_id,
                &["task-completed", &task_tag],
                "note",
                watermark.as_deref(),
            )
            .await;
        ctx.state
            .link_memory(
                &ctx.company_id,
                "memory",
                stored.memory_ref.as_deref(),
                "task",
                &ctx.task_id,
                &ctx.title,
            )
            .await;

        if !stored.collisions.is_empty() {
            report_collisions(ctx, &stored.collisions).await;
        }
    }

    Ok(())
}

/// Tell the human that two agents wrote about the same thing without seeing
/// each other (ADR-0026).
///
/// A notification, not an approval, and the difference is the design. An
/// approval gates an action that has not happened yet; here both writes are
/// already in the brain and the task is finished, so there is nothing left to
/// authorize. An approval whose only outcome is "seen" is a to-do list wearing
/// governance's clothes, and it would train people to click through the gate
/// that matters. This says what happened and names both sides; judging whether
/// they actually contradict is a human's job, because similarity cannot tell
/// agreement from disagreement.
async fn report_collisions(ctx: &SessionContext, collisions: &[crate::mcp::Collision]) {
    let top = &collisions[0];
    let others = collisions.len().saturating_sub(1);
    let also = if others > 0 {
        format!(" (and {others} more)")
    } else {
        String::new()
    };
    let body = format!(
        "While \"{}\" was running, something close to what it just recorded was written too:\n\n\u{2022} {}{also}\n\nBoth are stored. They may agree — this only says nobody saw the other.",
        ctx.title, top.title
    );
    let n = crate::notify::New {
        kind: crate::notify::kind::MEMORY_COLLISION,
        title: "Two agents wrote about the same thing",
        body: &body,
        params: json!({
            "task": ctx.title,
            "collisions": collisions,
        }),
        agent_id: None, // the system noticed, not an agent
        subject: Some(("task", &ctx.task_id)),
        approval_id: None, // nothing to authorize — see above
    };
    if let Err(e) = crate::notify::send(&ctx.state, &ctx.company_id, n).await {
        // Never fatal: the work is done and the memory is stored. A missing
        // notification is worth a line in the log, not a failed run.
        eprintln!("collision notification failed (ignored): {e}");
    }
}

/// A run directory the upgrade to `OVERMIND_RUNS_DIR` left in the data dir
/// (ADR-0054). Where agent work runs as its own uid, it stands behind the hold
/// now, and nothing that runs in the run's cage can read it again. Where it
/// does not, nothing stands in the way and the run is read as before.
fn left_in_data_dir(config: &crate::Config, run_dir: &Path) -> bool {
    crate::sandbox::drops_to_agent_uid(config) && left_behind(config, run_dir)
}

/// [`left_in_data_dir`] without the question of who is asking.
fn left_behind(config: &crate::Config, run_dir: &Path) -> bool {
    let runs = config.runs_dir();
    runs != config.data_dir.as_path()
        && run_dir.starts_with(&config.data_dir)
        && !run_dir.starts_with(runs)
}

/// Diff of everything the session changed (committed or not) against the
/// commit its clone started from. Run in the run's cage (ADR-0052).
pub async fn session_diff(state: &AppState, session_id: &str) -> Result<String, RunnerError> {
    let row: Option<(String, Option<String>, String)> = sqlx::query_as(
        "SELECT workspace_path, base_sha, task_id FROM agent_task_sessions WHERE id = ?",
    )
    .bind(session_id)
    .fetch_optional(&state.pool)
    .await?;
    let Some((workspace_path, base_sha, task_id)) = row else {
        return Err(RunnerError::NotFound("session"));
    };
    let Some(base_sha) = base_sha else {
        return Err(RunnerError::Invalid("session has not started yet".into()));
    };
    let run_dir = Path::new(&workspace_path);
    if left_in_data_dir(&state.config, run_dir) {
        let company: Option<(String,)> =
            sqlx::query_as("SELECT company_id FROM tasks WHERE id = ?")
                .bind(&task_id)
                .fetch_optional(&state.pool)
                .await?;
        let lang = match company {
            Some((company_id,)) => crate::i18n::company_language(state, &company_id).await,
            None => String::new(),
        };
        return Err(RunnerError::Invalid(
            crate::i18n::run_left_in_data_dir_diff(&lang),
        ));
    }
    let from_before = git_dir_from_before(state, &task_id, session_id, run_dir).await;
    let readable: Vec<PathBuf> = from_before.iter().cloned().collect();
    let cage = crate::sandbox::Cage {
        run_dir,
        readable: &readable,
    };
    // A throwaway index, built from the base. The run's own is the agent's to
    // leave as it likes, and a session from before keeps its index in the
    // operator's repository, which is read-only now.
    let index = std::env::temp_dir().join(format!("overmind-index-{}", uuid::Uuid::new_v4()));
    // And for a session from before, a throwaway object dir with the
    // repository's own behind it: intent-to-add records an empty blob, and
    // the repository's object store is not written either.
    let objects = match &from_before {
        Some(_) => {
            let dir =
                std::env::temp_dir().join(format!("overmind-objects-{}", uuid::Uuid::new_v4()));
            tokio::fs::create_dir_all(&dir)
                .await
                .map_err(|e| RunnerError::Git(format!("cannot make an object dir: {e}")))?;
            crate::sandbox::hand_over(&state.config, &dir)
                .await
                .map_err(|e| RunnerError::Git(format!("cannot hand over an object dir: {e}")))?;
            Some(dir)
        }
        None => None,
    };
    let was_caged = run_was_caged(state, session_id).await;
    let caged = |args: &[&str]| -> Result<Command, RunnerError> {
        let mut cmd = caged_git(state, &cage, was_caged, args)?;
        cmd.env("GIT_INDEX_FILE", &index);
        if let (Some(objects), Some(common)) = (&objects, &from_before) {
            cmd.env("GIT_OBJECT_DIRECTORY", objects)
                .env("GIT_ALTERNATE_OBJECT_DIRECTORIES", common.join("objects"));
        }
        Ok(cmd)
    };
    let diff = async {
        run_git(caged(&["read-tree", &base_sha])?, Some(CAGED_GIT_TIMEOUT)).await?;
        // `git diff` ignores untracked files; intent-to-add makes new files
        // created by the agent show up in the diff without staging content.
        run_git(
            caged(&["add", "--intent-to-add", "--all"])?,
            Some(CAGED_GIT_TIMEOUT),
        )
        .await?;
        // What a person reviews is the bytes, not what a driver the agent
        // configured says they are.
        run_git(
            caged(&["diff", "--no-ext-diff", "--no-textconv", &base_sha])?,
            Some(CAGED_GIT_TIMEOUT),
        )
        .await
    }
    .await;
    let _ = tokio::fs::remove_file(&index).await;
    if let Some(objects) = &objects {
        let _ = tokio::fs::remove_dir_all(objects).await;
    }
    Ok(diff?.trim_end().to_string())
}

/// The git dir a session from before ADR-0052 needs read for its diff: its
/// repository's, when -- and only when -- the server itself registered a
/// worktree there under this session's id.
///
/// Decided from the server's own state, never from the run dir. The agent can
/// leave a `.git` file pointing anywhere, and whatever it pointed at would be
/// granted; session ids are not guessable, and the operator's repository is no
/// longer the agent's to write.
async fn git_dir_from_before(
    state: &AppState,
    task_id: &str,
    session_id: &str,
    run_dir: &Path,
) -> Option<PathBuf> {
    // A clone has a `.git` directory, a worktree a file: a cheap gate, not the
    // decision.
    if !tokio::fs::symlink_metadata(run_dir.join(".git"))
        .await
        .ok()?
        .is_file()
    {
        return None;
    }
    let (repo, _) = task_workspace(state, task_id).await.ok()?;
    let common = PathBuf::from(operator_git_dir(Path::new(&repo)).await.ok()?);
    tokio::fs::metadata(common.join("worktrees").join(session_id))
        .await
        .ok()?
        .is_dir()
        .then_some(common)
}

/// What a `code` run committed, brought back to the operator's repository as
/// its branch (ADR-0052 §3). `Ok(None)`: nothing was committed to bring.
///
/// The bundle is made in the cage, from the clone the agent had, and written
/// to a file of the server's through the one descriptor it is handed -- no
/// path the cage can reach. The server then reads that file with the
/// operator's config alone, and takes from it the one ref this run owns,
/// under `overmind/`, whatever else the bundle names.
async fn bring_back(ctx: &SessionContext) -> Result<Option<String>, RunnerError> {
    let row: Option<(String, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT branch, base_sha, repo_git_dir FROM agent_task_sessions WHERE id = ?",
    )
    .bind(&ctx.session_id)
    .fetch_optional(&ctx.state.pool)
    .await?;
    // Never started, or nothing left of it: there is no clone to read. And a
    // session without a recorded git dir is a worktree from before ADR-0052,
    // whose commits are in the operator's repository already.
    let Some((branch, Some(base_sha), Some(repo))) = row else {
        return Ok(None);
    };
    if !ctx.worktree_dir.is_dir() {
        return Ok(None);
    }
    let dst = format!("refs/heads/{branch}");
    if !branch.starts_with("overmind/") || branch.contains("..") {
        return Err(RunnerError::Invalid(format!(
            "{dst} is not a branch of Overmind's"
        )));
    }
    let cage = crate::sandbox::Cage::new(&ctx.worktree_dir);
    let was_caged = run_was_caged(&ctx.state, &ctx.session_id).await;
    let tip = git_in_run(
        &ctx.state,
        &cage,
        was_caged,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            "--end-of-options",
            &format!("{dst}^{{commit}}"),
        ],
    )
    .await
    .map_err(|e| match e {
        RunnerError::Git(_) => RunnerError::Git("the branch is gone from the clone".into()),
        other => other,
    })?
    .trim()
    .to_string();
    if tip == base_sha {
        return Ok(None);
    }
    let dir = ctx.state.config.data_dir.join("bundles");
    crate::sandbox::mkdir_mode(&dir, 0o700)
        .map_err(|e| RunnerError::Git(format!("cannot make the bundles dir: {e}")))?;
    let path = dir.join(format!("{}.bundle", ctx.session_id));
    let _ = std::fs::remove_file(&path);
    let file = {
        use std::os::unix::fs::OpenOptionsExt;
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
            .map_err(|e| RunnerError::Git(format!("cannot make the bundle file: {e}")))?
    };
    let fetched = async {
        let mut bundle = caged_git(
            &ctx.state,
            &cage,
            was_caged,
            &["bundle", "create", "-", &dst, &format!("^{base_sha}")],
        )?;
        bundle.stdout(Stdio::from(file));
        run_spawned(bundle, Some(CAGED_GIT_TIMEOUT)).await?;
        let bundle_path = path.to_string_lossy();
        git(
            Path::new(&repo),
            &[
                "-c",
                "transfer.fsckObjects=true",
                // The owner's repository is repacked by the owner, never by
                // a server that is root in the image.
                "-c",
                "gc.auto=0",
                "-c",
                "maintenance.auto=false",
                "fetch",
                "--quiet",
                "--no-tags",
                "--no-write-fetch-head",
                "--no-recurse-submodules",
                &bundle_path,
                &format!("+{dst}:{dst}"),
            ],
        )
        .await
    }
    .await;
    let _ = std::fs::remove_file(&path);
    fetched?;
    // What the chain records is what the operator's repository now holds,
    // read there: anything the agent left running could have moved the ref
    // in the clone between the first read and the bundle.
    let landed = git(
        Path::new(&repo),
        &["rev-parse", "--verify", "--end-of-options", &dst],
    )
    .await?;
    Ok(Some(landed))
}

#[cfg(test)]
mod server_git_tests {
    use super::{Path, clone_command, git_command, run_git};
    use tokio::process::Command;

    /// A home whose `.gitconfig` plants a hook and a template, as anything that
    /// has written there would (ADR-0053).
    fn plant_a_gitconfig(root: &Path, marker: &Path) -> std::path::PathBuf {
        let home = root.join("home");
        let hooks = root.join("hooks");
        let template = root.join("template");
        std::fs::create_dir_all(&home).expect("home");
        std::fs::create_dir_all(&hooks).expect("hooks");
        std::fs::create_dir_all(&template).expect("template");
        std::fs::write(template.join("planted-by-template"), "x").expect("template file");
        let hook = hooks.join("post-checkout");
        std::fs::write(
            &hook,
            format!("#!/bin/sh\necho ran >> '{}'\n", marker.display()),
        )
        .expect("hook");
        crate::sandbox::set_mode(&hook, 0o755).expect("hook mode");
        // Read beside any config file, whatever `GIT_CONFIG_GLOBAL` says.
        std::fs::create_dir_all(home.join(".config/git")).expect("xdg dir");
        std::fs::write(home.join(".config/git/ignore"), "*.planted\n").expect("xdg ignore");
        std::fs::write(
            home.join(".gitconfig"),
            format!(
                "[core]\n\thooksPath = {}\n[init]\n\ttemplateDir = {}\n",
                hooks.display(),
                template.display()
            ),
        )
        .expect("gitconfig");
        home
    }

    /// A repository with one commit, made with no configuration but its own.
    async fn seeded_repo(repo: &Path) {
        std::fs::create_dir_all(repo).expect("repo");
        for args in [
            &["init", "--quiet", "--initial-branch=main"][..],
            &["add", "."][..],
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "commit",
                "--quiet",
                "--allow-empty",
                "-m",
                "seed",
            ][..],
        ] {
            let mut cmd = Command::new("git");
            cmd.args(args)
                .current_dir(repo)
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .env("GIT_CONFIG_SYSTEM", "/dev/null");
            run_git(cmd, None).await.expect("seed the repository");
        }
    }

    /// What the host's `~/.gitconfig` says is not meant for a clone the server
    /// makes for an agent. Each command gets its own `HOME`, so the test
    /// process's environment stays alone; the pair below is the same steps with
    /// plain git, without which a clean result proves nothing.
    #[tokio::test]
    async fn the_servers_git_does_not_read_the_hosts_config() {
        let root = std::env::temp_dir().join(format!(
            "overmind-git-host-{}",
            uuid::Uuid::now_v7().simple()
        ));
        let marker = root.join("the-hook-ran");
        let home = plant_a_gitconfig(&root, &marker);
        let repo = root.join("repo");
        seeded_repo(&repo).await;
        let common = repo.join(".git");
        let common = common.to_string_lossy();

        // The server's way: its clone, then its checkout.
        let served = root.join("served");
        let mut clone = clone_command(
            &repo,
            &common,
            &served.to_string_lossy(),
            Path::new("/dev/null"),
        );
        clone.env("HOME", &home);
        run_git(clone, None).await.expect("the server's clone");
        let mut checkout = git_command(&served, &["checkout", "--quiet", "-b", "run"]);
        checkout.env("HOME", &home);
        run_git(checkout, None)
            .await
            .expect("the server's checkout");
        assert!(!marker.exists(), "a hook from the host's config ran");
        assert!(
            !served.join(".git/planted-by-template").exists(),
            "a template from the host's config reached the clone"
        );

        // The same steps with plain git: the plant is real.
        let plain = root.join("plain");
        let mut clone = Command::new("git");
        clone
            .args(["clone", "--quiet", "--no-checkout"])
            .arg(&*common)
            .arg(&plain)
            .env("HOME", &home)
            .env("GIT_CONFIG_SYSTEM", "/dev/null")
            .env_remove("GIT_CONFIG_GLOBAL")
            .env_remove("XDG_CONFIG_HOME");
        run_git(clone, None).await.expect("the plain clone");
        let mut checkout = Command::new("git");
        checkout
            .args(["checkout", "--quiet", "-b", "run"])
            .current_dir(&plain)
            .env("HOME", &home)
            .env("GIT_CONFIG_SYSTEM", "/dev/null")
            .env_remove("GIT_CONFIG_GLOBAL")
            .env_remove("XDG_CONFIG_HOME");
        run_git(checkout, None).await.expect("the plain checkout");
        // The file of ignores in `~/.config/git`, asked about in each clone.
        let ignored = |cmd: Command| async { run_git(cmd, None).await.is_ok() };
        let mut asked = git_command(&served, &["check-ignore", "-q", "a.planted"]);
        asked.env("HOME", &home);
        assert!(
            !ignored(asked).await,
            "the host's ~/.config/git/ignore reached the server's git"
        );
        let mut asked = Command::new("git");
        asked
            .args(["check-ignore", "-q", "a.planted"])
            .current_dir(&plain)
            .env("HOME", &home)
            .env("GIT_CONFIG_SYSTEM", "/dev/null")
            .env_remove("GIT_CONFIG_GLOBAL")
            .env_remove("XDG_CONFIG_HOME");
        assert!(
            ignored(asked).await,
            "the planted ignore is never read: a broken probe"
        );
        assert!(
            marker.exists(),
            "the planted hook never runs: a broken probe"
        );
        assert!(
            plain.join(".git/planted-by-template").exists(),
            "the planted template is never used: a broken probe"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
mod adapter_command_tests {
    use super::agent_command;
    use crate::db::AppState;

    async fn state_with(agent_cmd: Option<String>) -> AppState {
        let config = crate::Config {
            agent_cmd,
            ..crate::Config::default()
        };
        crate::init_with("sqlite::memory:", config)
            .await
            .expect("init in-memory db")
    }

    /// The pairing this whole thing turns on. `--dangerously-skip-permissions`
    /// is only defensible because the cage is what stops the agent; letting it
    /// escape onto an uncaged run would hand an unconstrained agent the whole
    /// machine, which is precisely what ADR-0023 exists to prevent.
    #[tokio::test]
    async fn the_permission_flag_never_travels_without_the_cage() {
        let state = state_with(None).await;
        let provider = crate::provider::current();
        assert!(
            agent_command(&state, provider, true, None, None)
                .contains("--dangerously-skip-permissions"),
            "a caged agent that cannot write is a read-only agent"
        );
        assert!(
            !agent_command(&state, provider, false, None, None)
                .contains("--dangerously-skip-permissions"),
            "uncaged, the CLI's own prompt is the only boundary left"
        );
    }

    /// Whatever the operator configured is theirs, cage or no cage. The escape
    /// hatch has to stay literal to be worth anything.
    #[tokio::test]
    async fn a_configured_command_is_left_exactly_as_written() {
        let state = state_with(Some("sh /my/stub.sh".into())).await;
        let provider = crate::provider::current();
        assert_eq!(
            agent_command(&state, provider, true, None, None),
            "sh /my/stub.sh"
        );
        assert_eq!(
            agent_command(&state, provider, false, None, None),
            "sh /my/stub.sh"
        );
    }
}

#[cfg(test)]
mod left_in_data_dir_tests {
    use super::*;

    #[test]
    fn a_run_from_before_the_runs_moved_is_known_as_one() {
        let apart = crate::Config {
            data_dir: PathBuf::from("/data"),
            runs_dir: Some(PathBuf::from("/runs")),
            ..crate::Config::default()
        };
        assert!(left_behind(&apart, Path::new("/data/worktrees/s1")));
        assert!(!left_behind(&apart, Path::new("/runs/worktrees/s1")));
        // A name that only starts with the same letters is not inside it.
        assert!(!left_behind(&apart, Path::new("/database/worktrees/s1")));

        let nested = crate::Config {
            runs_dir: Some(PathBuf::from("/data/runs")),
            ..apart.clone()
        };
        assert!(!left_behind(&nested, Path::new("/data/runs/worktrees/s1")));
        assert!(left_behind(&nested, Path::new("/data/worktrees/s1")));

        let together = crate::Config {
            runs_dir: None,
            ..apart
        };
        assert!(!left_behind(&together, Path::new("/data/worktrees/s1")));
    }
}

#[cfg(test)]
mod read_own_file_tests {
    use super::*;

    fn run_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("om-{name}-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&dir).expect("run dir");
        dir
    }

    /// A run dir that is a link names someone else's directory, and a name
    /// removed through it would be removed there.
    #[tokio::test]
    async fn a_run_dir_swapped_for_a_link_loses_nothing_elsewhere() {
        let dir = run_dir("swapped");
        let elsewhere = dir.join("elsewhere");
        std::fs::create_dir_all(&elsewhere).expect("elsewhere");
        std::fs::write(elsewhere.join("MEETING_REQUEST.json"), "{}").expect("write");
        let link = dir.join("run");
        std::os::unix::fs::symlink(&elsewhere, &link).expect("link");

        remove_own_file(&link, "MEETING_REQUEST.json").await;
        assert!(elsewhere.join("MEETING_REQUEST.json").exists());
    }

    /// `O_NOFOLLOW` stops a symbolic link, not a hard one: a second name for
    /// a file outside the run, made where the agent can write, is the same
    /// file. One the agent wrote has one name.
    #[tokio::test]
    async fn a_hard_link_to_a_file_outside_the_run_is_not_read() {
        let dir = run_dir("hard");
        let outside = dir.join("outside.txt");
        std::fs::write(&outside, "PRIVATE").expect("outside");
        let run = dir.join("run");
        std::fs::create_dir_all(&run).expect("run");
        std::fs::hard_link(&outside, run.join("HANDOFF.md")).expect("hard link");

        assert_eq!(read_own_file(&run, None, "HANDOFF.md", 100).await, None);
    }

    /// The byte budget is four bytes a character, and a cut there can land in
    /// the middle of one. That is a shorter text, not no text at all.
    #[tokio::test]
    async fn a_cut_inside_a_character_still_reads_the_text_before_it() {
        let dir = run_dir("utf8");
        // Eleven bytes of `a`, then `è` (two bytes) across byte twelve.
        std::fs::write(dir.join("NOTE.md"), "aaaaaaaaaaaèèè").expect("write");
        let text = read_own_file(&dir, None, "NOTE.md", 3).await;
        assert_eq!(text.as_deref(), Some("aaa"));
    }
}

#[cfg(test)]
mod ceiling_tests {
    use super::agent_command;
    use crate::db::AppState;
    use crate::governance::{BudgetCheck, dollars};
    // Through the trait, not at `failure_words` behind it: `Provider::failure`
    // is what a run calls, and it is where the clamp lives — a test that
    // reached under the boundary would stay green through a broken dispatch.
    use crate::provider::{Provider, claude_code::ClaudeCode};
    fn adapter_failure(output: &str) -> Option<String> {
        ClaudeCode.failure(output)
    }

    async fn default_state() -> AppState {
        crate::db::init_with("sqlite::memory:", crate::Config::default())
            .await
            .expect("in-memory db")
    }

    /// Cents are Overmind's unit and dollars are the flag's. The join between
    /// them is one place, and it has to survive the awkward numbers.
    #[test]
    fn cents_become_the_dollars_the_flag_expects() {
        assert_eq!(dollars(4981), "49.81");
        assert_eq!(dollars(5000), "50.00");
        assert_eq!(dollars(7), "0.07");
        assert_eq!(dollars(70), "0.70");
        assert_eq!(dollars(100), "1.00");
    }

    /// A run's own reservation is what it is about to spend. Counting it against
    /// itself would hand the adapter a ceiling of roughly nothing, which is the
    /// mistake that turns a second layer into a broken product.
    #[test]
    fn a_runs_own_estimate_is_not_subtracted_from_its_ceiling() {
        let check = BudgetCheck {
            fits: true,
            spent: 1000,
            reserved: 500,
            estimate: 50,
            cap: 5000,
        };
        assert_eq!(check.headroom(), Some(3500));
    }

    /// An uncapped agent gets no ceiling: there is nothing to promise, and a
    /// number invented here would be a limit nobody asked for.
    #[test]
    fn an_uncapped_agent_gets_no_ceiling() {
        let check = BudgetCheck {
            fits: true,
            spent: 0,
            reserved: 0,
            estimate: 50,
            cap: 0,
        };
        assert_eq!(check.headroom(), None);
    }

    /// Already over is zero, not negative — and zero must not reach the flag,
    /// which is checked separately below.
    #[test]
    fn an_agent_already_at_its_cap_has_no_headroom() {
        let check = BudgetCheck {
            fits: false,
            spent: 6000,
            reserved: 0,
            estimate: 50,
            cap: 5000,
        };
        assert_eq!(check.headroom(), Some(0));
    }

    #[tokio::test]
    async fn the_ceiling_reaches_the_adapter_only_when_there_is_one() {
        let state = default_state().await;
        let provider = crate::provider::current();
        let with = agent_command(&state, provider, true, None, Some(4981));
        assert!(with.contains("--max-budget-usd 49.81"), "{with}");

        // Uncapped: no flag at all.
        let without = agent_command(&state, provider, true, None, None);
        assert!(!without.contains("--max-budget-usd"), "{without}");

        // Zero would refuse the run at its first token, and whether it may run
        // at all is the gate's decision, already made before we got here.
        let zero = agent_command(&state, provider, true, None, Some(0));
        assert!(!zero.contains("--max-budget-usd"), "{zero}");
    }

    /// A configured adapter is left exactly as written — a stub is not a CLI
    /// that has ever heard of this flag.
    #[tokio::test]
    async fn a_configured_command_gets_no_ceiling_bolted_on() {
        let state = crate::db::init_with(
            "sqlite::memory:",
            crate::Config {
                agent_cmd: Some("sh /my/stub.sh".into()),
                ..crate::Config::default()
            },
        )
        .await
        .expect("in-memory db");
        let provider = crate::provider::current();
        assert_eq!(
            agent_command(&state, provider, true, None, Some(4981)),
            "sh /my/stub.sh"
        );
    }

    /// The envelope for a ceiling stop carries no `result`, so without
    /// recognising it the whole event reads "agent exited with code 1". This is
    /// the real payload, as measured on 2026-08-17.
    #[test]
    fn a_run_stopped_by_its_ceiling_says_so_and_says_what_to_do() {
        let observed = r#"{"is_error":true,"subtype":"error_max_budget_usd","terminal_reason":"budget_exhausted","errors":["Reached maximum budget ($0.05)"],"type":"result"}"#;
        let said = adapter_failure(observed).expect("a ceiling stop is a reportable failure");
        assert!(said.contains("budget cap"), "{said}");
        assert!(said.contains("Reached maximum budget"), "{said}");
        assert!(said.contains("Raise the cap"), "{said}");
    }

    /// The pre-existing path still wins where the adapter wrote prose.
    #[test]
    fn an_adapters_own_words_are_preferred_when_it_has_any() {
        let said = adapter_failure(r#"{"is_error":true,"result":"Credit balance is too low"}"#)
            .expect("prose is a reportable failure");
        assert_eq!(said, "Credit balance is too low");
    }

    /// And an error list is better than an exit code when there is no prose.
    #[test]
    fn an_error_list_beats_an_exit_code() {
        let said = adapter_failure(r#"{"is_error":true,"errors":["the model refused"]}"#)
            .expect("an error list is a reportable failure");
        assert_eq!(said, "the model refused");
    }
}
