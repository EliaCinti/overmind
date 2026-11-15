//! How this Overmind pays for the work it does (ADR-0030).
//!
//! Since [ADR-0012](../../docs/adr/0012-budgets-and-governance.md) the budget
//! has been money: cents reserved, cents spent, a monthly cap. That is exactly
//! right when an API key is paying, and beside the point under a subscription,
//! where there is no dollar to run out of — only a window, a quota inside it,
//! and a refusal at the end. The cap survives either way (it is also the brake
//! on a looping agent), but what it *promises* is different, and an interface
//! that says the same thing in both is wrong in one of them.
//!
//! So the economy is detected rather than configured. A setting that can
//! disagree with reality is a setting that will, and here the disagreement is a
//! bill.
//!
//! # Reading the CLI's answer
//!
//! `claude auth status --json`, measured in all three states that occur
//! (2026-08-17, claude 2.1.233):
//!
//! | | `authMethod` | `apiKeySource` | `subscriptionType` |
//! |---|---|---|---|
//! | a key and a login together | `claude.ai` | present | `null` |
//! | a login alone | `claude.ai` | **absent** | `"max"` |
//! | a key alone (the image) | `api_key` | present | absent |
//!
//! **`authMethod` does not discriminate** — it answers `claude.ai` in two
//! opposite situations, and reading it would have produced exactly the wrong
//! answer on a developer's machine, which is where both credentials usually
//! live. What discriminates is the *presence* of `apiKeySource` and a non-null
//! `subscriptionType`.
//!
//! The precedence rule falls out of that rather than being imposed: when both
//! are present the key wins, which is what the CLI itself warns — *"claude.ai
//! connectors are disabled because ANTHROPIC_API_KEY or another auth source is
//! set and takes precedence over your claude.ai login"*. Note that the
//! subscription fields go `null` in that state: the CLI is telling us the plan
//! is not the thing paying.

use serde_json::Value;

use crate::accounts::{Kind, Source};
use crate::db::{AppState, Config};

/// Which economy this Overmind is running in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Economy {
    /// An API key pays. Spend is money, and the cap is a ceiling in dollars.
    Key {
        /// There is a claude.ai login here too, and the key is winning.
        ///
        /// Worth its own field rather than a footnote: this is the state where
        /// somebody signed in, believes their plan is covering the work, and is
        /// being billed instead. The CLI warns about it in a log line nobody
        /// reads, which is not the same as being told.
        overrides_login: bool,
    },
    /// A subscription pays. Spend is quota inside a window we cannot see; the
    /// plan's name is reported when the CLI gives one, because "max" is more
    /// use to a person than "subscription".
    Subscription { plan: Option<String> },
    /// We could not tell — said rather than assumed. Assuming the wrong one
    /// either bills someone who thought they were on a plan, or promises a
    /// dollar ceiling that is not enforcing anything.
    Unknown { kind: UnknownKind, reason: String },
}

/// Why the economy is unknown — machine-readable, because the interface acts
/// on the difference (M22). "Not signed in" has a remedy the UI can name;
/// "custom adapter" is deliberate and must stay quiet; everything else is a
/// probe that failed. A UI string-matching the English `reason` would break
/// the day the sentence improves, which is exactly the defect this avoids.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnknownKind {
    /// The default adapter answered: nobody is signed in. Remediable, and the
    /// interface should say how before a first turn burns on discovering it.
    NotSignedIn,
    /// A custom `OVERMIND_AGENT_CMD` is configured and was deliberately never
    /// interrogated. Not a problem to warn about.
    CustomAdapter,
    /// The probe ran and could not be read: a failure, a timeout, an
    /// unrecognised shape, or simply not asked yet.
    Unreadable,
}

impl UnknownKind {
    pub fn slug(&self) -> &'static str {
        match self {
            UnknownKind::NotSignedIn => "not_signed_in",
            UnknownKind::CustomAdapter => "custom_adapter",
            UnknownKind::Unreadable => "unreadable",
        }
    }
}

impl Economy {
    /// Does the cap correspond to money that will actually be charged?
    pub fn is_metered(&self) -> bool {
        matches!(self, Economy::Key { .. })
    }
}

// ---------- who pays, when both could (ADR-0037, over ADR-0051's accounts) ----------

/// The vendor ADR-0037's switch was about: the one the configured CLI bills.
fn vendor() -> &'static str {
    crate::provider::current().vendor()
}

/// The choice as the API words it, read off the accounts: `plan` while a key
/// is linked and is not the one paying, `detected` otherwise (ADR-0030's rule
/// -- whatever the probe found, which with a key present is the key).
///
/// Answered from the database, not from a marker beside it: the marker could
/// disagree with what an agent is actually handed, and the accounts are what
/// it is handed.
pub async fn pay_with_slug(state: &AppState) -> &'static str {
    let Ok(all) = crate::accounts::list(&state.pool).await else {
        return "detected";
    };
    let mine = || all.iter().filter(|a| a.provider == vendor());
    let a_key_is_linked = mine().any(|a| a.kind == Kind::Key);
    let a_key_pays = mine().any(|a| a.kind == Kind::Key && a.active);
    if a_key_is_linked && !a_key_pays {
        "plan"
    } else {
        "detected"
    }
}

/// Record the choice by activating an account, and say who paid before so a
/// refused choice can be put back exactly.
///
/// `plan`: the most recently linked subscription pays; with none linked,
/// nobody does, and the CLI falls back on the host's login -- the plan
/// ADR-0037 meant before accounts existed, kept until the accounts panel
/// replaces it (M34 step 4). `detected`: the key pays, the environment's
/// first; with no key, a subscription.
pub async fn prefer_plan(
    state: &AppState,
    plan: bool,
) -> Result<Option<String>, crate::accounts::AccountError> {
    let all = crate::accounts::list(&state.pool).await?;
    let mine: Vec<_> = all.iter().filter(|a| a.provider == vendor()).collect();
    let before = mine.iter().find(|a| a.active).map(|a| a.id.clone());
    let newest = |kind: Kind| {
        mine.iter()
            .filter(|a| a.kind == kind)
            .max_by_key(|a| &a.created_at)
    };
    let pick = if plan {
        newest(Kind::Subscription)
    } else {
        mine.iter()
            .find(|a| a.kind == Kind::Key && a.source == Source::Environment)
            .or_else(|| newest(Kind::Key))
            .or_else(|| newest(Kind::Subscription))
    };
    match pick {
        Some(a) if !a.active => {
            crate::accounts::activate(state, &a.id).await?;
        }
        Some(_) => {}
        None if plan => crate::accounts::deactivate_provider(state, vendor()).await?,
        None => {}
    }
    Ok(before)
}

/// Put back whoever paid before a choice that had to be refused.
pub async fn restore_payer(
    state: &AppState,
    before: Option<String>,
) -> Result<(), crate::accounts::AccountError> {
    match before {
        Some(id) => crate::accounts::activate(state, &id).await.map(|_| ()),
        None => crate::accounts::deactivate_provider(state, vendor()).await,
    }
}

/// An economy that is declared rather than asked: an override, or a custom
/// adapter nobody can interrogate.
fn declared(config: &Config) -> Option<Economy> {
    if let Some(declared) = &config.economy_override {
        return Some(declared.clone());
    }
    // A custom adapter is not necessarily Claude Code, and `auth status` is not
    // a contract any adapter signed. Better to not know than to run somebody
    // else's binary with arguments we invented.
    config.agent_cmd.as_ref().map(|_| Economy::Unknown {
        kind: UnknownKind::CustomAdapter,
        reason: "a custom OVERMIND_AGENT_CMD is configured, so Overmind cannot ask it how it pays"
            .into(),
    })
}

/// [`detect`], asked with the credential an agent would be spawned with now.
///
/// The probe has to see exactly what a run will see: asked with any other
/// credential it answers about an account nobody is paying with.
pub async fn detect_for(state: &AppState) -> Economy {
    if let Some(declared) = declared(&state.config) {
        return declared;
    }
    match crate::accounts::for_spawn(state, crate::provider::current()).await {
        Ok(creds) => detect(&state.config, &creds).await,
        Err(crate::accounts::AccountError::NoActiveAccount(_)) => Economy::Unknown {
            kind: UnknownKind::NotSignedIn,
            reason: "no active account is connected for this provider".into(),
        },
        Err(e) => Economy::Unknown {
            kind: UnknownKind::Unreadable,
            reason: format!("the active account cannot be read: {e}"),
        },
    }
}

/// Ask the adapter CLI how it is authenticated.
///
/// **Run as the agent, not as the server.** In the image the server is root and
/// the agent's credentials live in the agent's home; a probe run as the server
/// would answer confidently about the wrong home directory — and would report
/// "not signed in" for a perfectly well signed-in agent.
///
/// Not caged: this is our own command with our own arguments, like `git` and
/// the memory server, which [ADR-0023](../../docs/adr/0023-os-level-sandboxing.md)
/// leaves outside on the same reasoning.
pub async fn detect(config: &Config, creds: &crate::accounts::Spawn) -> Economy {
    if let Some(declared) = declared(config) {
        return declared;
    }
    let provider = crate::provider::current();
    match probe(config, provider, creds).await {
        Ok(status) => provider.read_economy(&status),
        Err(reason) => Economy::Unknown {
            kind: UnknownKind::Unreadable,
            reason,
        },
    }
}

/// Run the provider's probe with `creds` and hand back its JSON answer, or
/// why there is none.
///
/// The command is the provider's; running it is ours (ADR-0048). As the agent
/// and not as the server: in the image the server is root and the credentials
/// live in the agent's home, so a probe run as the server answers confidently
/// about the wrong home directory.
async fn probe(
    config: &Config,
    provider: &dyn crate::provider::Provider,
    creds: &crate::accounts::Spawn,
) -> Result<Value, String> {
    let (bin, args) = provider.economy_probe();
    let mut cmd = crate::sandbox::as_agent(config, creds, bin);
    cmd.args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());

    let waited = tokio::time::timeout(std::time::Duration::from_secs(20), async {
        cmd.spawn()?.wait_with_output().await
    })
    .await;

    let out = match waited {
        Ok(Ok(out)) => out,
        Ok(Err(e)) => return Err(format!("could not run the agent CLI: {e}")),
        Err(_) => return Err("the agent CLI did not answer within 20s".into()),
    };
    if let Ok(v) = serde_json::from_slice::<Value>(&out.stdout) {
        Ok(v)
    } else {
        let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
        Ok(serde_json::json!({ "raw": text }))
    }
}

/// Who a credential belongs to, as the provider's own probe says -- asked
/// once, when the account is connected, with that credential and no other.
///
/// `None` when the probe cannot be asked (a declared economy, a custom
/// adapter: the same honesty [`detect`] applies) or does not say; the label is
/// then `unknown` rather than anything guessed.
pub(crate) async fn label_for(
    state: &AppState,
    provider: &dyn crate::provider::Provider,
    kind: Kind,
    credential: &str,
) -> Option<String> {
    if declared(&state.config).is_some() {
        return None;
    }
    let creds = crate::accounts::Spawn::with(provider, kind, credential);
    let status = probe(&state.config, provider, &creds).await.ok()?;
    provider.account_label(&status)
}

/// Where a subscription stands in the window that is governing it right now.
///
/// Not a percentage — that lives only in the status line, which a headless run
/// never invokes (measured). What a headless run *does* get is better than
/// nothing and arguably better than a percentage: which window applies, when it
/// resets, and whether we are still allowed inside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanWindow {
    /// `five_hour` or `seven_day` — a plan has both, and this names the one
    /// doing the limiting at the moment.
    pub window: String,
    /// Unix epoch seconds at which this window resets. The countdown a person
    /// actually wants: "back at 14:30" beats "62% used".
    pub resets_at: i64,
    pub health: PlanHealth,
}

/// The adapter's own taxonomy, not our reading of its prose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanHealth {
    Allowed,
    /// `allowed_warning` — still working, close to the edge.
    Warning,
    /// `blocked` or `rejected` — the plan has run out for this window.
    Exhausted,
}

impl PlanHealth {
    /// Crate-visible since ADR-0048: the vocabulary is Overmind's, but the
    /// provider is what reads an adapter's word into it.
    pub(crate) fn read(status: &str) -> Option<Self> {
        match status {
            "allowed" => Some(PlanHealth::Allowed),
            "allowed_warning" => Some(PlanHealth::Warning),
            "blocked" | "rejected" => Some(PlanHealth::Exhausted),
            // A value the CLI grew after we were written. Silence beats
            // guessing which side of the line it falls on.
            _ => None,
        }
    }
}

/// What we know about each of a plan's windows, keyed by its name.
///
/// A plan has **both** a five-hour and a seven-day limit, and a run reports
/// whichever is governing it at that moment — so they are learned separately
/// and kept separately. A window nobody has reported yet is *absent*, not
/// assumed healthy: "we have not heard" and "you are fine" are different
/// sentences, and only one of them is true before the first report.
pub type PlanWindows = std::collections::BTreeMap<String, PlanWindow>;

/// The window names a plan actually has, in the order a person thinks about
/// them: the one that bites first, then the one behind it.
pub const PLAN_WINDOWS: [&str; 2] = ["five_hour", "seven_day"];

/// A window's reset moment as a readable UTC timestamp.
///
/// For the durable `title`/`body` of a notification and for a chat message,
/// which are written once and read later; the *client* words the countdown,
/// because "tra 2 ore" and "in 2 hours" differ in more than vocabulary and only
/// the reader's locale knows which is right (M16).
pub fn reset_time(window: &PlanWindow) -> String {
    chrono::DateTime::from_timestamp(window.resets_at, 0)
        .map(|t| t.format("%H:%M UTC").to_string())
        .unwrap_or_else(|| "an unknown time".to_string())
}

/// How a plan window reaches a client.
pub fn window_as_json(window: &PlanWindow) -> Value {
    serde_json::json!({
        "window": window.window,
        "resets_at": window.resets_at,
        "health": match window.health {
            PlanHealth::Allowed => "allowed",
            PlanHealth::Warning => "warning",
            PlanHealth::Exhausted => "exhausted",
        },
    })
}

/// One line for the startup log — and it says what the cap *means*, not only
/// which economy won, because that is the part a reader is about to act on.
pub fn describe(economy: &Economy) -> String {
    match economy {
        Economy::Key {
            overrides_login: true,
        } => "an API key — which is overriding a claude.ai login you are signed into. Unset ANTHROPIC_API_KEY to let the plan pay. The budget cap is a ceiling in real money".into(),
        Economy::Key {
            overrides_login: false,
        } => "an API key — the budget cap is a ceiling in real money".into(),
        Economy::Subscription { plan } => format!(
            "a subscription{} — the budget cap is an equivalent, not a charge. Of the plan itself, runs report which window is limiting and when it resets, not how much is left",
            plan.as_deref()
                .map(|p| format!(" ({p})"))
                .unwrap_or_default()
        ),
        Economy::Unknown { reason, .. } => {
            format!(
                "unknown — {reason}. The budget cap still brakes a looping agent, but do not read it as a promise"
            )
        }
    }
}

/// How this reaches a client.
///
/// Deliberately narrow. The CLI also returns `email`, `orgId` and `orgName`,
/// and Overmind has no use for any of them — putting somebody's address in a
/// response the browser reads would be collecting it for the sake of having
/// asked.
pub fn as_json(economy: &Economy) -> Value {
    match economy {
        Economy::Key { overrides_login } => serde_json::json!({
            "kind": "key", "metered": true, "overrides_login": overrides_login
        }),
        Economy::Subscription { plan } => serde_json::json!({
            "kind": "subscription", "metered": false, "plan": plan
        }),
        Economy::Unknown { kind, reason } => serde_json::json!({
            "kind": "unknown", "metered": false, "reason": reason,
            "unknown_kind": kind.slug()
        }),
    }
}

#[cfg(test)]
mod tests {
    // The rule these exercise moved to the provider (ADR-0048) — what a
    // payload MEANS is one CLI's knowledge — while the vocabulary it answers
    // in stays here. The tests follow the function rather than the file.
    use super::*;
    use crate::provider::claude_code::read;
    use serde_json::json;

    /// The state on a developer's machine: both credentials present. The key is
    /// what will be billed, and the CLI says so by nulling the plan fields.
    #[test]
    fn a_key_beside_a_login_is_a_key() {
        let observed = json!({
            "loggedIn": true, "authMethod": "claude.ai", "apiProvider": "firstParty",
            "apiKeySource": "ANTHROPIC_API_KEY", "email": null, "orgId": null,
            "orgName": null, "subscriptionType": null
        });
        assert_eq!(
            read(&observed),
            Economy::Key {
                overrides_login: true
            },
            "a login is being overridden here, and the person deserves to know"
        );
    }

    /// The same machine with the key unset. `authMethod` has not moved — which
    /// is the whole reason it cannot be the thing we read.
    #[test]
    fn a_login_alone_is_a_subscription_and_names_the_plan() {
        let observed = json!({
            "loggedIn": true, "authMethod": "claude.ai", "apiProvider": "firstParty",
            "email": "someone@example.com", "orgId": "3e091994", "orgName": "an org",
            "subscriptionType": "max"
        });
        assert_eq!(
            read(&observed),
            Economy::Subscription {
                plan: Some("max".into())
            }
        );
    }

    /// Inside the image, where only a key exists.
    #[test]
    fn a_key_alone_is_a_key() {
        let observed = json!({
            "loggedIn": true, "authMethod": "api_key", "apiProvider": "firstParty",
            "apiKeySource": "ANTHROPIC_API_KEY"
        });
        assert_eq!(
            read(&observed),
            Economy::Key {
                overrides_login: false
            },
            "no login to override in the image — only a key"
        );
    }

    /// `authMethod` answers `claude.ai` for both a key-and-login and a login
    /// alone, so a reading built on it is right half the time. Held as a test
    /// because it is the mistake this module exists to have already made.
    #[test]
    fn the_auth_method_field_is_not_the_discriminator() {
        let with_key = json!({
            "loggedIn": true, "authMethod": "claude.ai",
            "apiKeySource": "ANTHROPIC_API_KEY", "subscriptionType": null
        });
        let without = json!({
            "loggedIn": true, "authMethod": "claude.ai", "subscriptionType": "max"
        });
        assert_eq!(
            with_key.get("authMethod"),
            without.get("authMethod"),
            "the fixtures must agree here, or this test proves nothing"
        );
        assert_ne!(read(&with_key), read(&without));
    }

    /// The browser acts on `unknown_kind`, so it is a wire contract, not a
    /// debug detail: if the field vanished, the sign-in notice would silently
    /// never show again (M22).
    #[test]
    fn the_unknown_kind_reaches_the_wire() {
        let v = as_json(&read(&json!({ "loggedIn": false })));
        assert_eq!(v["kind"], "unknown");
        assert_eq!(v["unknown_kind"], "not_signed_in");
    }

    /// The payload a `setup-token` sign-in actually answers with (measured
    /// 21 Aug 2026, the day the first person completed the in-product flow
    /// and the success message never came): no key source, no plan name,
    /// `authMethod: "oauth_token"`. The token is minted only for
    /// subscribers, so this is the subscription economy, plan unnamed.
    #[test]
    fn an_oauth_token_is_a_subscription_with_no_named_plan() {
        let out = read(&json!({
            "loggedIn": true, "authMethod": "oauth_token", "apiProvider": "firstParty"
        }));
        assert_eq!(out, Economy::Subscription { plan: None }, "{out:?}");
    }

    #[test]
    fn not_signed_in_is_not_a_guess() {
        let out = read(&json!({ "loggedIn": false }));
        // The kind is what lets the interface offer the remedy (M22) — and
        // only here: every other unknown must NOT invite a sign-in.
        assert!(
            matches!(
                out,
                Economy::Unknown {
                    kind: UnknownKind::NotSignedIn,
                    ..
                }
            ),
            "{out:?}"
        );
        assert!(!out.is_metered());
    }

    /// Signed in, and the CLI named neither. We have not seen this; the point is
    /// that meeting it does not silently become whichever branch came first.
    #[test]
    fn a_shape_we_do_not_recognise_is_unknown() {
        let out = read(&json!({ "loggedIn": true, "authMethod": "something-new" }));
        assert!(
            matches!(
                out,
                Economy::Unknown {
                    kind: UnknownKind::Unreadable,
                    ..
                }
            ),
            "{out:?}"
        );
    }

    /// Only a key means money, and `is_metered` is what the rest of the system
    /// asks before promising a dollar ceiling.
    #[test]
    fn only_a_key_is_metered() {
        assert!(
            Economy::Key {
                overrides_login: false
            }
            .is_metered()
        );
        assert!(!Economy::Subscription { plan: None }.is_metered());
        assert!(
            !Economy::Unknown {
                kind: UnknownKind::Unreadable,
                reason: String::new()
            }
            .is_metered()
        );
    }
}

#[cfg(test)]
mod plan_tests {
    // The rule these exercise moved to the provider (ADR-0048) — what a
    // payload MEANS is one CLI's knowledge — while the vocabulary it answers
    // in stays here. The tests follow the function rather than the file.
    use super::*;
    use crate::provider::claude_code::plan_window_in;

    /// The event exactly as measured on 2026-08-17, from a headless
    /// `--output-format stream-json --verbose` run on a subscription.
    const OBSERVED: &str = r#"{"type":"system","subtype":"init","model":"claude-opus-5"}
{"type":"rate_limit_event","rate_limit_info":{"status":"allowed","resetsAt":1786983000,"rateLimitType":"five_hour","overageStatus":"rejected","overageDisabledReason":"out_of_credits","isUsingOverage":false},"uuid":"7cde8dec","session_id":"dd7de845"}
{"type":"assistant","message":{}}
{"type":"result","subtype":"success","total_cost_usd":0.01}"#;

    #[test]
    fn a_stream_run_reports_which_window_is_governing_and_when_it_resets() {
        let window = plan_window_in(OBSERVED).expect("the observed run reports a window");
        assert_eq!(window.window, "five_hour");
        assert_eq!(window.resets_at, 1_786_983_000);
        assert_eq!(window.health, PlanHealth::Allowed);
    }

    /// The adapter's own taxonomy, read rather than interpreted. `blocked` and
    /// `rejected` are what a plan running out looks like — which is why
    /// exhaustion can be recognised exactly here, and could not be recognised
    /// at all from the prose of a failed `-p json` run.
    #[test]
    fn the_status_vocabulary_is_the_adapters_and_not_ours() {
        assert_eq!(PlanHealth::read("allowed"), Some(PlanHealth::Allowed));
        assert_eq!(
            PlanHealth::read("allowed_warning"),
            Some(PlanHealth::Warning)
        );
        assert_eq!(PlanHealth::read("blocked"), Some(PlanHealth::Exhausted));
        assert_eq!(PlanHealth::read("rejected"), Some(PlanHealth::Exhausted));
        // A value the CLI grows after us is not silently sorted onto a side.
        assert_eq!(PlanHealth::read("something_new"), None);
    }

    /// A long run can report more than once, and the newest is the one still
    /// true.
    #[test]
    fn the_last_report_wins() {
        let two = format!(
            "{}\n{}",
            r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed","resetsAt":1,"rateLimitType":"five_hour"}}"#,
            r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed_warning","resetsAt":2,"rateLimitType":"seven_day"}}"#
        );
        let window = plan_window_in(&two).expect("a window");
        assert_eq!(window.window, "seven_day");
        assert_eq!(window.resets_at, 2);
        assert_eq!(window.health, PlanHealth::Warning);
    }

    /// Under an API key there is no such event at all, and the absence must
    /// read as "no plan window" rather than as a parse failure.
    #[test]
    fn a_run_that_says_nothing_about_a_plan_reports_no_window() {
        assert_eq!(
            plan_window_in(r#"{"type":"result","subtype":"success","total_cost_usd":0.01}"#),
            None
        );
        assert_eq!(plan_window_in(""), None);
    }

    /// An event missing the fields we need is not half a window.
    #[test]
    fn an_incomplete_report_is_no_report() {
        assert_eq!(
            plan_window_in(r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed"}}"#),
            None
        );
    }

    #[test]
    fn a_window_reaches_a_client_with_its_health_named() {
        let json = window_as_json(&PlanWindow {
            window: "five_hour".into(),
            resets_at: 1_786_983_000,
            health: PlanHealth::Exhausted,
        });
        assert_eq!(json["window"], "five_hour");
        assert_eq!(json["resets_at"], 1_786_983_000_i64);
        assert_eq!(json["health"], "exhausted");
    }

    #[test]
    fn the_observed_event_is_json_we_can_actually_parse() {
        // Guards the fixture itself: a typo here would make every test above
        // pass against a string that is not the thing we measured.
        let lines: Vec<&str> = OBSERVED.lines().collect();
        assert_eq!(lines.len(), 4);
        for line in lines {
            serde_json::from_str::<Value>(line).expect("every observed line is json");
        }
    }
}

#[cfg(test)]
mod override_tests {
    // The rule these exercise moved to the provider (ADR-0048) — what a
    // payload MEANS is one CLI's knowledge — while the vocabulary it answers
    // in stays here. The tests follow the function rather than the file.
    use super::*;
    use crate::provider::claude_code::read;
    use serde_json::json;

    /// The one state this slice exists for: signed in with a plan, billed to a
    /// key. Nothing is broken, which is precisely why it goes unnoticed.
    #[test]
    fn a_key_over_a_login_is_reported_as_overriding_it() {
        let both = json!({
            "loggedIn": true, "authMethod": "claude.ai",
            "apiKeySource": "ANTHROPIC_API_KEY", "subscriptionType": null
        });
        assert_eq!(
            read(&both),
            Economy::Key {
                overrides_login: true
            }
        );
    }

    /// A key with nothing behind it — the image — is not overriding anything,
    /// and saying it were would be a warning that trains people to ignore
    /// warnings.
    #[test]
    fn a_key_alone_is_not_overriding_anything() {
        let alone = json!({
            "loggedIn": true, "authMethod": "api_key",
            "apiKeySource": "ANTHROPIC_API_KEY"
        });
        assert_eq!(
            read(&alone),
            Economy::Key {
                overrides_login: false
            }
        );
    }

    /// Both are metered — what is shadowed changes the sentence, never the
    /// arithmetic.
    #[test]
    fn overriding_or_not_a_key_still_means_money() {
        for overrides_login in [true, false] {
            assert!(Economy::Key { overrides_login }.is_metered());
        }
    }

    /// The startup line names the fix, not just the fact. "You are on a key"
    /// tells someone nothing they can do; "unset ANTHROPIC_API_KEY" does.
    #[test]
    fn the_startup_line_says_how_to_get_the_plan_back() {
        let said = describe(&Economy::Key {
            overrides_login: true,
        });
        assert!(said.contains("ANTHROPIC_API_KEY"), "{said}");
        assert!(said.contains("overriding"), "{said}");

        let quiet = describe(&Economy::Key {
            overrides_login: false,
        });
        assert!(
            !quiet.contains("overriding"),
            "a key with nothing behind it must not cry wolf: {quiet}"
        );
    }

    #[test]
    fn the_client_is_told_which_of_the_two_it_is() {
        let loud = as_json(&Economy::Key {
            overrides_login: true,
        });
        assert_eq!(loud["overrides_login"], true);
        assert_eq!(loud["metered"], true);
        let quiet = as_json(&Economy::Key {
            overrides_login: false,
        });
        assert_eq!(quiet["overrides_login"], false);
    }
}

#[cfg(test)]
mod exhaustion_tests {
    // The rule these exercise moved to the provider (ADR-0048) — what a
    // payload MEANS is one CLI's knowledge — while the vocabulary it answers
    // in stays here. The tests follow the function rather than the file.
    use super::*;
    use crate::provider::claude_code::plan_window_in;

    /// Exhaustion is a status, not a sentence. This is the whole reason the
    /// pause path could be wired at all: M18 left it open "once we can
    /// recognise it reliably", and prose in an unknown language was never going
    /// to be reliable.
    #[test]
    fn a_blocked_window_is_recognised_without_reading_any_prose() {
        let blocked = r#"{"type":"rate_limit_event","rate_limit_info":{"status":"blocked","resetsAt":1786983000,"rateLimitType":"seven_day"}}"#;
        let window = plan_window_in(blocked).expect("a window");
        assert_eq!(window.health, PlanHealth::Exhausted);
        assert_eq!(window.window, "seven_day");
    }

    /// `allowed_warning` is close to the edge, not over it. Pausing a room on a
    /// warning would stop work that was still permitted — the opposite of the
    /// "transient and external" reasoning that makes pausing right at all.
    #[test]
    fn a_warning_is_not_an_exhaustion() {
        let warned = r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed_warning","resetsAt":1,"rateLimitType":"five_hour"}}"#;
        let window = plan_window_in(warned).expect("a window");
        assert_ne!(window.health, PlanHealth::Exhausted);
        assert_eq!(window.health, PlanHealth::Warning);
    }

    /// The reset moment is written down readably for the durable record, and
    /// left to the client to turn into a countdown (M16).
    #[test]
    fn a_reset_moment_is_readable_in_the_durable_record() {
        let said = reset_time(&PlanWindow {
            window: "five_hour".into(),
            resets_at: 1_786_983_000,
            health: PlanHealth::Exhausted,
        });
        assert!(said.contains("UTC"), "{said}");
        assert!(said.contains(':'), "{said}");
    }

    /// A timestamp we cannot make sense of does not become a confident lie
    /// about when work resumes.
    #[test]
    fn an_impossible_reset_moment_says_it_does_not_know() {
        let said = reset_time(&PlanWindow {
            window: "five_hour".into(),
            resets_at: i64::MAX,
            health: PlanHealth::Exhausted,
        });
        assert!(said.contains("unknown"), "{said}");
    }
}
