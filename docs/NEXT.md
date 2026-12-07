# What comes after 0.1

*Written 22 August 2026, the day 0.1.1 shipped. The [roadmap](ROADMAP.md) records what was built and how each milestone was accepted; this file says what comes next, in the order it should come, and why that order. When a milestone here opens, it moves to the roadmap as `in-progress` and this file shrinks.*

## Where 0.1 leaves us

Twenty-seven milestones: a company with a CEO you talk to, memory, a hash-chained audit with the actor inside, budgets in both economies with an estimate learned from the ledger, the cage, the door, invites and membership, a published multi-arch image. What is **not** yet true, and what this plan is built around:

1. **Nobody has used it for a week.** Every milestone was closed by tests and a live acceptance; three of them (M23 daily use, M24/M25 the two-machine walk, M27 the fresh-machine install) still carry *the owner's half* of their acceptance. Until those walks happen, the next milestone is a guess.
2. **A code run's diff has nowhere to land.** The task drawer shows the diff; the branch stays in the worktree; the product has no verb for "take it" — the person merges by hand with git. That is the loop's missing last step.
3. **The data has no way out.** One owner, one SQLite, one brain per company, one Docker volume — and today an unplugged SSD proved the volume can vanish under a running factory. There is no backup, no export, no restore.
4. **The walks are by hand.** Every UI acceptance so far was a person (or a Playwright script run once from a laptop). Nothing in CI opens a browser; a regression in the door, the onboarding or the inbox would ship green.
5. **The audit chain is trusted but unseen.** The actor flows to the API (`actor_name`), approvals and meetings say who decided — but there is no page that shows the chain itself, and no history of decided approvals once they leave the inbox.
6. **It is a desk product.** Decisions reach a person who is mostly away from the desk, and the interface assumes a mouse and a wide screen; there is no way to be told on a phone that a run waits, and no secure context on the tailnet for a phone to be told in.
7. **It reaches only your tailnet.** The door was designed for a network you own; a team, a phone on cellular, someone you will never add to a tailnet cannot get in without exposing a port the door was not hardened for — no second factor, no per-IP limit, a claim anyone can take on an unclaimed instance.

## The order, and why

> **8 Nov 2026 — where the work stands, in the order it should be finished.**
> Updates the block of 28 Oct, whose *Now* is done. M36a's four slices are on
> `main` ([ADR-0050](adr/0050-a-loop-that-converges-and-a-stop-that-is-not-a-crash.md),
> #110–#113); its week live on *TravelAgency* is paused on the owner's word,
> not cancelled. **M25** closed on the owner's word, without the two-machine
> walk, which stays in *A week of use* below; **M32** closed on its Accept, and
> its slice C, the free graphical road, waits here to be decided on evidence
> about who installs. Ahead of the plan, because the cage was found open: the
> native instance no longer grants `~/.config` and `~/.local` (#116); on Docker
> Desktop an agent could reach Overmind's own data, closed and released as
> **0.3.0** with an advisory (#117, GHSA-cr22-mp4p-vj89); a meeting request is
> read as the handoff is (#120). The cancelled task a run brings back is fixed
> (#115); that the run itself goes on spending stays a debt (*Debts from the
> attempts cap*, below).
>
> **Now — M34, through the accounts.** [ADR-0051](adr/0051-an-account-is-connected-not-configured.md)
> and [the plan of 28 Oct](plans/2026-10-28-more-than-one-mind.md) turn slice 4
> into a store of accounts and a panel to connect them. Step 4 (Accounts panel
> UI + native agent private home under `<data_dir>/agent-home`) is complete
> ([ADR-0053](adr/0053-the-cage-grants-nothing-the-host-runs.md) decision 6),
> closing the `~/.claude` write hole on native instances. Next is slice 5 (the
> catalogue / models), then Codex and Google.
>
> **Then — M35, then M36b**, in the order ADR-0050 fixed: the check before the
> triggers.
>
> **After that**, the two debts that protect the owner's data first — *Updating,
> and the way back* and *A way back in for the owner who forgot the password*,
> both small and both already bitten — then the queue below in its existing
> order: from diff to landed, the browser walk in CI, the chain seen, Overmind
> in your pocket, the door on the open internet. The `ClaimedOwner` extractor
> and the order of `pay_with` travel with whichever of these next touches the
> door or the cage.


> **13 Nov 2026 — the studio, and where it enters the order (accepted by the
> owner).** The owner asked for agents that share one place under
> his eyes, at three depths. It is designed in
> [ADR-0055](adr/0055-agents-share-a-studio.md) and
> [its plan](plans/2026-11-13-the-studio.md), and stands in the roadmap as
> **M37 to M40**, all `todo`. Nothing above changes: M34 finishes first.
>
> The proposed order: **the two debts M37 stands on** (*a run can read the MCP
> token of a run alongside it*, in *Debts from the cage*; *moving a task does
> not stop its run*, in *Debts from the attempts cap*), each a PR of its own;
> then **M37**, which touches `mcp_server.rs`, a new `studio.rs`, a second
> socket and the web app, and so does not wait on M35's check; then **M35 and
> M36b** as ADR-0050 fixed them; then **M38**, then **M39**, each after its
> measurements. **M40 does not open before M35 and M36b are done** and M38 and
> M39 have had a week of real use: the third level needs a run that is
> checked and an approval that knows what cannot be undone.
>
> The working folder chosen at first start (designed with the owner on 6 Nov,
> not yet planned) and M39's named folders share their rules for which paths
> may be named. Whichever is built first writes them once.

> **23 Aug:** *Tools in the agent's hand* jumped the queue as **M28** — a real need named it (a Blender company for the owner's house, ADR-0036), which is exactly the rule at the bottom of this file. The milestones below keep their names; their numbers shift by one when they open.

### A week of use *(the owner's milestone)*
Not a development milestone: the owner uses Overmind for real work for a week, does the **two-machine walk over Tailscale** with a friend (closes M24 and M25), has the friend install it on a fresh machine with `docker compose pull && up` (closes M27), and writes down every friction **in the order it bit**. Those frictions are the backlog for what follows, ahead of anything below — the roadmap's own doctrine since M23: *dogfood first, then fix what actually hurt.*

**Accept:** M23, M24, M25, M27 marked `done` on the owner's word; a list of frictions, ranked. *29 Aug 2026: M23, M24, M27 (and M29) closed on his word; the frictions are the list above. M25 waits for his word on the shared-company half of the walk.*

### Backup and restore
*Opened 29 Aug 2026 as **M31** ([ADR-0044](adr/0044-the-archive-is-the-instance.md)); the milestone, its slices and its Accept live in the roadmap now. What was sketched here — the archive, the verified chain, the restore into a fresh instance — is there in its decided form; the token is sealed by a passphrase rather than carried in the clear, and the scratch dirs stay out.*

### Updating, and the way back
*Measured 1 Sep 2026, while accepting M31.* Updating **forward** is already safe and needs nothing: `docker compose up -d --pull always` replaces the container, never the volumes; the compose declares `name: overmind`, so an update run from any directory finds the same data; and migrations are cumulative, so an instance on 0.1.0 can go straight to the newest with no stepping stones. Updating is opt-in — nothing moves until that line is run — and staying put is a deliberate edit of `image:` ([ADR-0043](adr/0043-the-compose-file-is-the-installers.md)).

**Going back is where it stops.** `sqlx::migrate!` runs at boot and there is no schema-version guard, so an older binary meeting a database a newer one has migrated exits with `Migrate(VersionMissing(...))` and refuses to start. Failing closed is right — nothing is corrupted — but three things follow that we tell nobody: there is **no downgrade**; **an archive is not a rollback**, because a restore needs an *empty* instance, so going back means emptying the volume and restoring into it; and **nothing prompts an archive before an update**, so the person who needs one is exactly the person who does not have one. The error itself names a migration number and no remedy.

M31 built the machinery; what is missing is the moment it is used on its own. The shape, cheapest first: at boot, when migrations are about to be applied that were not there before, **take an archive into the configured backup folder** (`OVERMIND_BACKUP_DIR`, whose default is `<data>/backups/` — the boot-time archive must follow the configuration, not the default), **named for the version being left** — the one instant when the need is certain and the data is still the old version's. And **make the refusal speak**: record which version last opened the database, so an old binary can say *"this data was written by a newer Overmind (0.3.x); this is 0.2.3 — update again, or start empty and restore an archive"* instead of a migration number.

**Accept:** update across a migration and find an archive of the previous version waiting, without having asked for it; roll the image back and read a sentence that says what happened and what to do; empty the volume, restore that archive, and be back where you were.

### Choosing the payer writes first and asks afterwards
*From the security review of the payer control, 3 Sep 2026.* `pay_with` writes `<data>/pay-with-plan`, **then** probes, then rolls the marker back if the answer is wrong. The rollback is a `remove_file`, and when it fails the request answers `500` with the marker still set — so the instance is left hiding the key from every agent while the person was told the change did not happen. My change made that path more reachable, not less: "nobody is signed in" used to be accepted silently and now takes the rollback.

The order is backwards for a reason that no longer holds. The probe reads the marker through the sandbox, so the only way to ask "who would pay if the key were hidden" was to hide it for real. Give the probe that question directly — an argument saying *pretend the key is out* — and the write happens once, after the answer, with nothing to undo. It also removes the window where a concurrent run spawns against a marker that is about to be withdrawn.

Small, and it touches the cage's command construction, so it wants its own change rather than a corner of another one.

### The sign-in and the cage, before they move *(read first)*
*A `/code-review medium` aimed deliberately at what ADR-0048 has **not** yet touched — `claude_auth.rs` and `sandbox.rs` as they stand — asked for on 5 Sep 2026 because the three slices done so far turned up six real pre-existing bugs each time the boundary made two distant pieces of code adjacent. Fifteen findings. I verified the five below in the code myself rather than relaying them.*

**Five that should not wait for the extraction.**

1. **A retry can hang the server, permanently.** `start()` holds the global `FLOW` lock while it kills a stale child and installs a new flow. The *old* reader thread is blocked on that same lock; when it wakes it calls `slot.as_mut()` — which now hands it the **new** flow — and does `child.wait()` on a live process **while holding the mutex**. Every later `status`, `submit_code` and `start` blocks forever, and since the axum handlers call them synchronously, tokio workers go with them. The path is the one the stale branch was written for: a flow stuck exchanging for two minutes, and the person clicks *Retry*. There is no flow id, so the epilogue cannot tell whose flow it is holding.

2. **A credential can reach the log in the clear, in the branch written to prevent that.** All four sites read `scrub_secrets(&tail(&f.output, N))` — the truncation happens *inside*, so the scrubber only ever sees the last N characters. `scrub_secrets` recognises a secret by the literal `sk-ant`, so when the prefix falls outside the window and the body does not, 40-odd characters of a live token pass through untouched into the `Failed` state, the UI tail, and `eprintln!`. Scrub the whole transcript, then truncate.

3. **And `strip_ansi` can split a token so the scrubber never sees it whole.** It turns `\r` into `\n`; `find_token` reads the raw bytes for exactly that reason, but `scrub_secrets` reads the stripped text and scans runs of `[A-Za-z0-9_-]`. A carriage return mid-token yields a short prefix run with no `sk-ant` and a long body run with no `sk-ant`: both printed as-is, and rejoining the two lines gives the credential back.

4. **Choosing to pay by key does not stop the plan from being billed.** *(Closed in M34 step 3, commit 777d1d0).* `keep_key_away` was gated on `plan_is_preferred`; `inject_oauth_token` was gated on nothing. With ADR-0051 the sandbox takes `accounts::Spawn`, which removes every provider credential variable and injects only the active account's.

5. **An agent can kill the server from inside the cage.** `chown_tree` recurses once per directory level with no depth cap, inside `spawn_blocking`'s 2 MiB stack, over a tree the previous run wrote. A deep enough directory makes the *next* hand-over overflow and abort the process. An explicit worklist with a depth limit costs nothing.

**And one the cage's own promise depends on:** `caged()` builds a Landlock ruleset to answer a boolean and throws it away; `command()` then builds a second one against a filesystem that may have changed. `caged()` returning true is what grants `--dangerously-skip-permissions`, so a build that succeeds in the predicate and fails in the command leaves an **uncaged** run holding the caged flag. Build the `Confinement` once and pass it to both.

**Six more that travel with `sign_in` when it moves** *(All closed in M34 step 3 / ADR-0051, commits 9503c1a, 0b9191d, ae15ad5, e944536)*:
- the `agent_cmd` guard makes sign-in structurally unreachable for a second provider: moved into `Provider::sign_in`, with custom adapter checked only on paste-back for the vendor it replaces;
- `token_path` was one fixed filename with no provider component, and `backup.rs` had the same fixed shape: credentials now live in `credentials/<provider>/<id>/secret`, and archive format 2 seals all accounts in `secrets/accounts.enc`;
- `find_token` anchored on `sk-ant-` and `scrub_secrets` on `sk-ant`: credential extraction moved into each provider, and redaction is by value (`secrets::scrub`) registered in `secrets::register`;
- `clock_skew_secs` hardcoded `api.anthropic.com`: now judged against the provider's own clock reference URL;
- `adapter_paths()` read the *server's* `HOME`: now reads the agent's home where configured (`/home/agent` in the image), and defaults to `<data_dir>/agent-home` on native instances (closed in M34 step 4);
- `GET /api/claude-auth` re-ran the probe on every poll: probe runs once at link time (`accounts::link`), and polling reads cached state.

Also closed from NEXT's list: a failed respawn drops the killed flow from the slot; the 300 ms sleep is taken with the lock released; abandoned flows are stopped on poll after ten minutes; the child process is reaped outside the lock; unreadable secrets return `AccountError` rather than being swallowed; `sandbox.rs:421`'s doc comment restored to `command()`.

### More than one mind for hire *(a second provider, and who pays for it)*
**Designed in [ADR-0048](adr/0048-a-provider-is-a-capability-not-a-name.md), 4 Sep 2026.** The survey there supersedes the estimate below in two places: the seam is nine members rather than six, and the hard part is not the interface — it is that a provider which cannot report what a turn cost makes the budget cap silently stop applying, because `runner.rs` treats a missing cost as ordinary.
*Asked 3 Sep 2026, after the payer gap below.* The owner wants agents on models other than Claude's — added with an API key, and where the provider allows it, with a subscription. The subscription question has a real answer, and it is more encouraging than expected; the engineering question has a harder one.

**Who actually allows a subscription, checked 3 Sep 2026, corrected 28 Oct.** Two of the three major agent CLIs still do; Google's stopped on 18 Jun 2026 ([ADR-0051](adr/0051-an-account-is-connected-not-configured.md)). The shape holds for all three — drive a CLI, ask it who pays — since Google's key works headless:

| Provider | Subscription path | API key |
|---|---|---|
| Claude Code | Pro / Max, via `setup-token` | yes — **already both, today** |
| OpenAI Codex CLI | ChatGPT Plus, Pro, Business, Edu, Enterprise — browser login or `codex login --device-auth` | yes |
| Gemini CLI | **none since 18 Jun 2026**: it no longer serves personal Google accounts or Google AI Pro / Ultra, and Antigravity CLI, their successor, has no headless sign-in | yes — an AI Studio key, headless |
| Everything else — DeepSeek, Mistral, xAI, local models | none | key only, through an OpenAI-shaped endpoint |

One detail worth carrying over rather than rediscovering: Codex's ChatGPT sign-in **auto-creates an API key** in the selected org, which can then quietly become the payer. That is the same deception Overmind already names for Anthropic — a key silently overriding a login — so the `overrides_login` idea generalises, and the probe must ask each CLI, not assume.

**What it costs, measured rather than guessed.** `OVERMIND_AGENT_CMD` looks like an adapter seam and is not one. `runner.rs` builds a literal `claude -p … --model … --output-format stream-json --verbose --include-partial-messages`, hands the cap to a Claude-Code flag, and reads Claude Code's own event envelope for cost; `economy.rs` refuses to probe a custom adapter at all, on the stated grounds that `auth status` is not a contract anybody else signed; `claude_auth.rs` drives `setup-token` on a pty. Three files assume the name, and more than that assume the shape.

So a second provider is not a catalogue entry. It is a **provider trait** with six honest members: how a turn is invoked, how its stream is read, how a turn's cost is learned, how the payer is probed, how a sign-in is driven, and which models it offers. Each new provider is then a small implementation rather than a new set of `if`s — and the first one costs the abstraction, which is why this is a milestone and not a patch.

**Do it in this order**, because each step is worth having before the next exists:
1. **The trait, with Claude Code as its only implementation.** No new behaviour, no new provider; the existing suite is the proof that nothing moved. This is the whole risk of the milestone, taken once, against tests that already exist.
2. **A second provider, complete** — Codex CLI first, because its subscription is the one most Overmind owners already pay for, and because its auto-created key exercises the payer logic hardest.
3. **Per-provider payer**, reusing the org view's control: each configured provider says who pays for it and can be switched there, since a company may reasonably run Claude on a plan and something else on a key.
4. **Entitlement, then a company default** — the part written below: an agent cannot be hired onto a model this instance cannot actually run, and a company sets one default instead of ten decisions.
5. **Gemini CLI**, once the trait has survived two.

**Accept:** an owner adds a second provider from the interface, signs into it with a subscription where the provider allows one, hires an agent onto one of its models, and that agent does a real task — while another agent keeps working on Claude, and the org view says truthfully who is paying for each.

### Who pays, and on which model *(from the org view)*
*Found in use on 3 Sep 2026, on a Mac with `ANTHROPIC_API_KEY` in the shell.* Overmind went straight to the key and never offered the subscription. The striking part is not that the road is missing — **it is built, and locked.**

**Both halves of the subscription road already work, and the ordinary setup can reach neither.** `SignInNotice` holds a full guided sign-in — `claudeAuthStart`, the clock-skew warning, the code paste — and shows itself only when there is *no* way to pay at all (`unknown_kind == "not_signed_in"`). `PayerNotice` holds the switch, and shows itself only when a key is *beating* a login (`kind == "key" && overrides_login`). A key present and no login satisfies neither condition, so the person sees nothing, and the product's own answer — connect the plan, then choose it — is unreachable from the product. Today it costs `claude setup-token` in a shell.

Underneath, the machinery is sound and needs no change: `prefer_plan` writes `<data>/pay-with-plan`, and while that marker exists `sandbox.rs` strips `ANTHROPIC_API_KEY` from every command run as the agent, so the CLI bills the plan. **That is also why the order matters** — the switch only hides the key; hiding it with no login behind it leaves the agent with no credentials at all. Sign in first, choose second. The current gate enforces that ordering by accident, at the price of hiding the road.

**The org view is where this belongs**, not in notices that appear when the system decides something is wrong. `EconomyNote` already names who pays, above the chart, and already carries the *undo* (`back to key`, whenever the plan was chosen). It is half a control today: the way back exists, the way forward does not. Make it symmetric — paying with a key offers *connect the subscription* (the guided flow, moved here) and then *let the plan pay*; paying with the plan keeps its undo. One place, both directions, reachable whether or not anything is contested.

**And the model catalogue does not know who pays.** `Model` is `{ id, display_name, vision }` — nothing about entitlement. The hire dialog offers every model whatever the economy is, so an agent can be put on a model the subscription does not grant and the refusal arrives at run time, in the adapter's words, as a failed task. The choice also exists **per agent** only (a trait, passed as `--model`): a company cannot say "everyone runs on Sonnet unless I say otherwise", so ten agents are ten decisions and a change of mind is ten edits.

In order of what it costs a person today:
1. **The payer, from the org view** — the symmetric control above. Small, and it unlocks work already written.
2. **Entitlement in the catalogue.** Each model declares which economies reach it; the hire dialog offers what *this* instance can run and greys the rest with the reason, rather than letting a task fail to teach it. The plan's limits are not readable from outside the CLI ([ADR-0030](adr/0030-who-pays.md)), so this is a declared table kept honest by the probe that already asks who pays.
3. **A company default**, with an agent overriding it only for a reason, and the org view showing who differs.
4. **A warning before the switch**, once entitlement exists: moving to a plan that does not grant a model somebody is already on should be said before the change, not at the next run.

**Accept:** on an instance paying with a key, the org view offers the subscription, the guided sign-in completes there, and choosing the plan changes who pays without touching a shell; the hire dialog does not offer a model this instance cannot run; a company sets a default and a new agent inherits it.

### From diff to landed
The loop's last step. After review, a person can **land** a code run: merge its branch into the workspace's default ref (fast-forward or merge commit, the repo's history kept honest), or — when the repository has a remote and `gh` is signed in — **open a pull request** with the task's brief as the description and the diff as the body. Both are the human's verb, audited with the actor; an agent never lands its own work. Conflicts are reported, not resolved by a machine.

**Accept:** a code task completes, the diff is reviewed, *Land* merges it into the default branch and the board shows it; with a remote, *Open a PR* produces a PR whose description names the task. Held by tests against a real local repository.

### The browser walk, in CI
Every acceptance walk that has ever been done by hand, done by a machine on every pull request: the door (claim, login, invite, sign-up), onboarding (found, language, skip repo), the company (delete by name), members, a gated task through the inbox with the actor's name, the org view's life-line. Playwright against the real server with a stub adapter — no API key, no money — on the Linux runner; screenshots on failure. The wiki's guides become executable.

**Accept:** the walk is a CI job, green on a PR that changes nothing and red on one that breaks the door.

### The chain, seen
A page for the audit chain: the events of a company, each with its actor's name, kind, time and payload; the verify result at the top; filters by kind and actor. And a **history** of approvals and meetings — decided, by whom, when — so the inbox can stay a place for what is pending. The thing the product is proudest of, finally visible without `curl`.

**Accept:** the page shows the chain and says "verified"; break the chain in the test and the page names the block.

### Overmind in your pocket
The owner's ask, and the right shape for it. A person who runs a company of agents is mostly *away from it* — and what reaches them is a decision: approve a start, allow a meeting, answer the CEO, glance at the board. That is a phone's job. Overmind is already reachable from a phone over Tailscale (iOS and Android have it), with no cloud in between; the hard part of "an app" is done. The rest comes in stages, cheapest and most honest first:

- **A · HTTPS on the tailnet, verified.** A service worker and push need a secure context, and the documented way to reach Overmind today is plain HTTP on the tailnet address. `tailscale serve` gives the machine an HTTPS name and a certificate for free; verify it against the door (cookie `Secure`, `OVERMIND_COOKIE_SECURE=on`), the WebSocket's origin guard and the live updates — and write the result into the wiki, where today it is only promised for a reverse proxy.
- **B · The decision surfaces, mobile-first.** The inbox, the meeting room, the chat and the board laid out for a hand: one column, thumb-reachable actions, nothing that needs a hover. Installable as a PWA — an icon on the home screen, full screen, no store, no signing, no review.
- **C · "Waiting on you", pushed.** Web Push (VAPID keys minted by the server, kept under the data dir) for exactly the notifications that wait on a person; tapping one opens the item. Nothing else pushes — the phone is for deciding, not for watching.
- **D · A native shell, only if B and C prove insufficient** — and, if it comes, **built with Overmind**: a company *Overmind Mobile*, a workspace on the app's repository, the CEO drafting the team, every diff reviewed by the owner and landed through M30's verb, the costs in the ledger. Documented as a walk, not claimed as a demo: the strongest proof the product can give that it does real work is to ship a piece of itself.

**Accept:** from a phone on the tailnet, over HTTPS: sign in, get a push that a run waits, approve it, see the board move — without an app store. D has its own acceptance when it opens.

### The door on the open internet
M33 reaches you and the two friends on your tailnet. Reaching *more* people — a team, a phone on a cellular network, someone you will never add to a tailnet — means a port on the internet, and there the security stops being "the network is mine" and becomes "the door holds on its own". The principle that does not move: **never a cloud of ours in the middle.** The server stays yours; the phone and the others come in through the same door. What changes is how much that door has to hold, and what it is honest to say about it.

- **A · The ways to widen reach, cheapest and safest first, each verified and written down.** *Share the tailnet*: invite a device into it (Tailscale node sharing; identity stays at the network layer, nothing public). *Tailscale Funnel*: a public HTTPS name through Tailscale's relay, TLS terminated for you, the door carrying the whole weight — no certificate to own, a bandwidth ceiling to know about. *A VPS with Caddy*: a domain you own, TLS by Caddy, `OVERMIND_COOKIE_SECURE=on`, the image pulled from GHCR — a compose file with Caddy in it, ready to copy. Three doors, one server, your data still on it.
- **B · A door that holds on a public port.** Today's door was designed for a tailnet: argon2id, hashed sessions, invites, a per-name rate limit. A public port needs more, and each is a test before it is a feature: a **second factor** for every account — passkeys (WebAuthn) first, TOTP as the fallback — because a password alone on the internet is a promise nobody should make; **per-IP rate limiting** that reads the real client behind a proxy; a **session list with revoke** ("this phone, that laptop"); security headers (HSTS, CSP) set by the server rather than hoped for from a proxy; and a **claim that cannot be stolen**: an unclaimed instance is open by construction, so an instance that is not on loopback prints a one-time setup code at first boot and refuses any claim without it.
- **C · The threat model, rewritten as the boundary moves.** "The door guards the port; nothing guards a hostile host" stays true; what changes is who can reach the port. Every new claim in B gets its adversarial test in `the_door.rs` — a stolen password without the second factor, a forged claim on a public port, a revoked device that keeps trying — and the model says which exposure (tailnet, Funnel, VPS) each protection is *for*.
- **D · Distribution, without a store of our own.** The image is public already; this adds the one-file VPS template, the wiki page that walks the three doors, and — for the phone — M33's PWA over the same public door, so "install it" is a link, not an account with us.

**Accept:** the same Overmind reached three ways — tailnet, Funnel, VPS — by a person with a passkey on a phone off the tailnet; an attacker with the password alone stays out; an unclaimed instance on a public port cannot be claimed without the code. Threat model rows for each, named by their tests.

### A way back in for the owner who forgot the password
M24 built the door properly and left it with no key under the mat, by construction: there is no reset route, and there is no mail server to send a link from — the `/auth` routes are state, `claim`, `signup`, `invites`, `login`, `logout` and `last-company`, and none of them takes you back in without the password. On 12 Sep 2026 the owner of this very instance was locked out of it: a session still valid in `auth_sessions` for another three weeks, a cookie no longer in any browser, and no way to present the password the argon2id hash was made from. The way back was a hand-written script against `overmind.sqlite` — container stopped, database backed up, `users.password_hash` replaced in place, the user *not* deleted, because that is the one move that cannot be undone by hand: `company_members` cascades, so the companies survive with nobody left who may enter them — and if the owner ever minted an invite, the delete fails outright on `invites.created_by`, which does not. That worked, and that it had to be invented on the spot is the finding.

- **The proof of ownership is the host, not an inbox.** Whoever can read `data/` already holds every secret the instance has; asking them to also prove an email address buys nothing and adds a server we refuse to run. Recovery therefore happens *on the machine*, and nowhere else — never an HTTP route, because a route is a second door and the whole point of M24 was to have one.
- **The binary should own it.** `overmind-server` reads one argument today, `--version`; anything else — `--help` included — falls through to binding the port and dies on `AddrInUse`. A `reset-password <name>` subcommand that refuses while a server is listening, prompts without echo, writes the hash with the parameters the server itself uses, backs the database up first, and revokes every row in `auth_sessions` for that user — a reset is also what an owner does when they fear a stolen cookie, and the cookie must not outlive it — replaces the script anyone would otherwise write badly under pressure.
- **A reset is an event.** The chain carries an `actor` on everything an authenticated request appends; a password changed from the host is at least as worth recording as a failed login, and it is the one audit row that says *how* someone got back in.
- **Not a recovery code at first boot.** The claim code in B above works because it guards a machine nobody owns yet. A code minted the day you install and needed the day you are locked out is the same thing you already lost.
- **While it does not exist, say so.** The wiki should carry the manual procedure — stop, back up, replace the hash, never delete the user — so that the person who needs it is not inventing it at the moment they are most inclined to do something destructive.

**Accept:** an owner who has forgotten the password gets back in with one documented command on the host, without touching SQLite by hand, without losing a company; every session that user had is gone afterwards; `--version` still answers; and the audit chain shows the reset.

### Then, when someone needs them
- **Per-company roles and member removal** — deferred in ADR-0033 until a real need names them; the two-machine walk will say whether it has.
- **Quorum on meeting requests** — deliberately absent (seconding would burn a turn per invitee before the human answers); revisit only if the per-agent and per-company limits prove insufficient in use.
- **Declared permissions, policed** — `repo:write`, `web:read` and the rest are compiled into the brief, not enforced; enforcing them means the cage speaking the permission vocabulary. Large; worth it only once agents are trusted with more than they are today.
- **Native Linux and Windows** — the image is the path and CI tests it; native builds would prove a port we are not doing.
- **A plugin system, role templates from a marketplace** — icebox; not before a second person has asked.

## Small debts from the first live walk (23 Aug 2026)

- **A run can hand back less than it made, and say nothing.** `files::collect_files` stops at `MAX_ARTIFACTS` (200) with a bare `return out` (`files.rs:206`), so a run producing more simply loses the rest: the session still reports `completed`, the drawer shows the first 200, and neither the task, the artifact list nor the audit chain records that anything was dropped. Found on 6 Sep 2026 by a review of the README's claim that the cap "stops" a run — it does not stop anything, it truncates. Either the cap refuses the run the way the budget ceiling does, or it records the count it discarded; silently is the one option that is wrong. Sits naturally with **M35**, whose whole subject is a run not being believed about its own output.

Found while the owner drove the Casa San Vito company; each is small, none is urgent, all are real:

- **Characterization is barely editable after hire.** Tools got their endpoint and chips (ADR-0036); `multimodal` did not — a modeler hired without it cannot be handed a sketch until someone edits the database. The right shape is one `POST /agents/{id}/traits` taking a validated `TraitsPatch` (revision `patch`, same rules as hire), and the org chart's edit row growing the few fields that matter: multimodal, autonomy, model.
- **Duplicate attachments read twice.** The same file uploaded twice to a thread is listed twice ("BozzaCasa.jpeg, BozzaCasa.jpeg") and copied over itself in the run dir. Dedup by (filename, size) at listing time, or say "×2".
- **A manual board move to *in progress* runs nobody.** The transition is legal but inert — either offer the start when the column changes, or say plainly that starting lives on the task.
- **An unclaimed instance is open to more than the claim.** `require_owner` returns `Ok` while `users` is empty and the wall waves the whole API through — right for claiming, wrong for everything else: `/economy/pay-with`, `/api/accounts*` (list, connect a key, activate, disconnect, sign in — M34 step 3), the `/claude-auth/*` aliases and `/auth/invites` all answer a stranger who reaches the port of a box nobody has claimed yet. M31's export took its own `require_claimed_owner` predicate rather than widen the hole; the general fix is a `ClaimedOwner` extractor (or a `require_owner` that tells "claimable" from "owner-only"), and it wants an ADR first — which routes stay open before the claim *is* the first-run flow.
- **The CEO reports a deliverable it cannot see.** Twice on 27 Aug the CEO's unprompted update opened with "its `ARTIFACT.md` is not in the shared folder — I report what it declares, not what it contains", while the file sat at `data/artifacts/<session>/ARTIFACT.md` (23 KB and 21 KB) and in `task_artifacts`. The CEO was honest about the gap; the gap should not exist. Either the path it is told to read is not where artifacts land, or it is told nothing and goes looking. The digest that wakes it should carry the artifact's path — and the text, when it is short — in the same words the runner uses.

## Debts from the scheduler fix (7 Sep 2026)

Found by the review of the wakeup fix (a refusal is the wakeup's outcome, and the wakeup moves on); each written down here rather than widening a bugfix:

- **Three suites still build their own multipart body.** `tests/common::upload` now exists and checks the status; `remedies.rs` and `universal_io.rs` call it. `characterization.rs:62`, `from_plan_to_work.rs:318` and `execution.rs:679` still carry a hand-rolled builder each, with a different signature — the next change to the attachments contract (part name, disposition, boundary) is three edits that could be one.
- **The refused tasks are only prose in the audit row.** `agent.wakeup_processed` carries `remedies` as data but the tasks declined, and why, only inside `outcome`. ADR-0050's repetition detector wants `refused: [{task_id, reason}]` beside it — add it there, where the fingerprint is defined, not before.

## Debts from the attempts cap (26 Oct 2026)

Found by the review of M36a slice 1; older than it, written down here rather than widening the slice:

- **Moving a task does not stop its run.** A run's end no longer writes over a task a person moved while it worked (cancelled, blocked, back in *To do*, or taken again by a later session — fixed by [the task knows its run](plans/2026-11-01-the-task-knows-its-run.md)), but the run itself goes on: a cancelled task's run spends until its own end, and its session is recorded with `applied: false`. Stopping it means reaching the process from `transition_task` — the handle in `state.running` and the cage's process group — so it wants a change of its own. Until then, a cancel stops the task, not the bill.

## Debts from a run that lost its task (6 Nov 2026)

Found by the review of [the task knows its run](plans/2026-11-01-the-task-knows-its-run.md). The first two are older than it, and it added one more way into each; written down rather than widening the fix:

- **A task finished by hand releases nothing.** `release_dependents` has one caller: the end of a run that held its task. A task taken to *Done* by hand keeps what waits on it waiting, forever and with no signal. Moved to *In review* under its run and then approved, a task now ends up there too; before the fix, the run's end released them. Releasing on the move to *Done* has to decide whose deliverables the dependents inherit, so it wants a change of its own.
- **In progress with nothing running.** A move by hand to *In progress* — review rejected, or blocked and put back — starts no run, and nothing moves the task again. Asked to start it, `start_existing` and the CEO answer `AlreadyRunning`, the false report ADR-0046 removed. Blocked and put back under a live run, a task now stays there when the run ends. `tasks.run_session_id` being NULL now tells the two cases apart: the answer can stop being a guess.
- **What reads a session does not read `applied`.** In the drawer, a session of a cancelled task reads `completed`, with nothing saying the outcome was set aside. Through MCP, `get_task` shows the newest session's `last_error` as the task's, even from a run that no longer held it. The column is there (migration 0035); neither reader looks at it.
- **Dependents inherit only the last attempt's deliverables.** `release_dependents` copies the artifacts of the session that finished. A task that took two attempts through a handoff has the first attempt's files on it, but what waits on it never receives them, and nothing says so. Before this change it was released at the first attempt instead, with only those.

## Debts from the clone (30 Oct 2026)

What [ADR-0052](adr/0052-a-run-owns-its-repository.md) left for later, written down rather than widening the fix:

- **Run dirs are never cleaned up, and a clone is bigger than a worktree was.** A worktree shared the operator's objects; a clone made `--no-hardlinks` copies them. Every `code` run now costs the size of the repository's `.git` plus its checkout, in `data/worktrees/<session>`, for good: 4.4 MB a run on Overmind's own repository, a hundred runs on a 200 MB repository is 20 GB. Worktrees were never removed either (ADR-0008, "not done yet"), so this was a debt before; now it grows faster. The policy wants a decision first — after the task lands? after N days? keep the last attempt only? — and the diff of a session whose clone is gone has to say so rather than fail.
- **`transfer.fsckObjects` on a bundle is measured only on git 2.54.** On the development Mac a malformed commit in a bundle is refused by the fetch (`fsck error in packed object`) and accepted without the option. The image installs Debian bookworm's git (2.39), and whether that version checks objects fetched from a bundle has not been verified. If it does not, run `index-pack --strict` over the bundle's pack first, or install a newer git in the image.
- **A worktree session still running at the upgrade cannot finish its work.** The cage no longer grants the operator's repository, and a worktree's git dir lives there: resumed after the restart, the agent's own git cannot read or commit. Its diff and its handoff's `git status` still work (read-only grant), and nothing is reported as lost — its commits were in the repository already. Rare — a run in flight across an upgrade — and it ends as a failed or empty attempt, not as damage; draining runs before an upgrade avoids it.
- **What the server fetches into a mounted repository is owned by the server — root, in the image.** The new `refs/heads/overmind/…` and the pack a bundle brings land as root in a directory mounted from the host, so the owner's own `git branch -D overmind/…` or `git gc` there can fail with permission denied. Not new: `git worktree add` as root did the same. The fix is to hand what the fetch wrote back to the repository's owner (the uid of its `.git`), and it wants a test inside the image.
- **A shallow repository with a remote-tracking `default_ref` cannot be cloned from.** Git does not copy a shallow repository locally: it clones it through `upload-pack`, which brings branches and tags only, so a base resolved from `origin/main` — or a bare SHA no branch reaches — is missing in the clone, and every run on that workspace fails at its start. `git worktree add` worked there. Rare for a workspace; the fix is to fetch the base sha into the clone explicitly, or to say so when the workspace is connected.

## Debts from the cage (6 Nov 2026)

What [ADR-0053](adr/0053-the-cage-grants-nothing-the-host-runs.md) and its review left for later:

- **Landlock may be dropped whole by a path that is a file. Not measured.** `landlock::allow` passes directory rights to any path, and the kernel is documented to answer `EINVAL` for those rights on a regular file. `build_landlock` then logs one line and returns `None`. If so, a native Linux host with `~/.claude.json` never has Landlock, and its agents are read-only. A file named in `OVERMIND_SANDBOX_READ` would do the same, and in the image that removes the isolation between runs while the startup line still names Landlock. The fix is to mask the rights to file rights when the path is not a directory, with `.claude.json` in the temp home of `an_agent_cannot_read_or_plant_in_the_hosts_config` so that CI's Linux job witnesses it.
- **A run's clone no longer gets what the host's git config sets for a checkout.** That is decision 5, and its cost was not stated. A repository using `filter=lfs` with the driver only in `~/.gitconfig` gets pointer files with no error, and `core.autocrlf` no longer applies. Files ignored only by a global ignore, such as `.env`, can be committed by an agent and come back on the run's branch. A repository's own `.gitignore` still works.
- **`-c safe.directory=<cwd>` does not match a workspace that is a subdirectory of its repository. Reasoned, not measured.** With the repository owned by another uid and the declaration only in `~/.gitconfig`, a run worked before this change and now fails at `rev-parse` with `dubious ownership`. The image has no such declaration, so it should already fail there. The fix is to declare the toplevel.
- **The startup line does not warn about a grant it could already judge.** An `OVERMIND_SANDBOX_ALLOW` still naming `~/.local/share/uv` keeps it writable, silently, and a read-only path under a writable grant stays writable. A `~/.claude` that is a link managed by the operator's dotfiles is no longer granted, so every run fails with the reason only in the server's stderr, once per build. All three can be said once, at startup.
- **Collecting deliverables can still be raced by a process the agent left running.** `collect_files` checks the root and each entry, then the server reopens each path to read and copy it. A `nohup` that outlives the run, since only the direct child is killed, could swap a file for a link in between, and the server, root in the image, would read the target. `read_own_handoff` already does this properly, walking `O_NOFOLLOW` from a descriptor. The fix is the same walk for the artifacts, and killing the run's whole process group before collecting.
- **A run can read the MCP token of a run alongside it. Read in the code, not tried.** `AgentMcpConfig` writes `overmind-mcp-<id>.json` in the temp dir, which every run may read and write, and `0600` does not separate runs of one uid. `mcp_server.rs` takes the company from the token, so a run could use another company's memory while that run lasts. Older than ADR-0053. The fix is a directory private to each run, outside its run dir so that `git add` never sees the file.
- **The cage allows `mach-lookup` with no filter, and whether that reaches outside it is not measured.** `launchctl print-disabled` answers from inside. If `launchctl submit` or `open` also work, a process starts outside the cage. Not tried, because it would create a real job; it needs a measurement on a throwaway account. A hard link to a denied file was tried, and the cage refuses it.
- **A read-only grant can still be redirected, and so can a grant in a race.** `OVERMIND_SANDBOX_READ` follows links, so a path named under a writable grant can be replaced with a link to `~/.config` and read at the next build. The README advises against the overlap without forbidding it. And a process left running could swap `~/.claude` between the `lstat` and the `canonicalize` of `path_the_agent_owns`, which matters once M34 closes that hole.

## Debts from the accounts panel (14 Nov 2026)

Found by the review of [the accounts panel](plans/2026-11-12-the-accounts-panel.md), written down rather than widening it:

- **A native run no longer finds a toolchain that finds itself through `$HOME`. Reasoned, not measured.** The agent's `HOME` is now `<data_dir>/agent-home` on a native instance too (ADR-0053 decision 6), also with the sandbox off. rustup's proxies look for `$HOME/.rustup` unless `RUSTUP_HOME` is set, so a `code` run that calls `cargo` can fail with *rustup could not choose a version*, even with `~/.rustup` and `~/.cargo` named in `OVERMIND_SANDBOX_READ` as the startup line advises. nvm, pyenv and Go's module cache resolve the same way. The image is unaffected (its home was always its own). The fix is to pass the toolchain's own variables (`RUSTUP_HOME`, `CARGO_HOME`, …) pointing at the server's install when the server's environment resolves them under its home, read-only, and to say so in the startup line. Check it on Casa before relying on a native code run.
- **Only a task start acts on the `connect_account` remedy.** A hire, a chat turn and a meeting are refused with the same remedy, but `HireAgentDialog`, the chat and the meeting views show the sentence and drop the button. Not a dead end: with no active account the economy reads `not_signed_in`, and `SignInNotice` opens the panel from the top of every page. The fix is one place that turns an `ApiError` carrying `connect_account` into the panel, used by every caller.
- **Two uncaged processes still read a config the agent can write. Read in the code, not measured.** The economy probe (`claude auth status --json`, `economy.rs`) and the sign-in CLI (`sign_in.rs`) run outside the cage with `HOME=<data_dir>/agent-home`, whose `.claude/settings.json` a caged agent may write. If either subcommand runs something that file names — an `apiKeyHelper`, a hook — that is a way out of the cage, as the server's user. Narrower than the hole this closes (the owner's own `~/.claude`, run at his next Claude Code session), but the startup line that admitted the old one is gone. The fix is to run both with a home of their own that no run can write, or to measure that neither reads `settings.json`, and then a threat-model line either way. Shared across companies too, as the owner's `~/.claude` was: one company's run can leave hooks for the next.
- **Disconnecting the active account promotes nobody**, even with another account of the same provider still connected, and every run of that provider is refused until the owner makes one active. Deliberate for now (the confirmation says so since this review); promoting one automatically is a default and wants a line in ADR-0051 first.

## Frictions from the two-machine walk (27 Aug 2026, in the order they bit)

The owner and a friend ran the walk: a fresh install on the friend's machine, shared over the tailnet. What bit, ranked:

1. **The subscription sign-in stuck.** The friend's code exchange answered an OAuth 400; the CLI said "Press Enter to retry" — a shape the flow did not know. The retry mints a *fresh* URL (new PKCE challenge), so re-offering the old link loops on 400 forever; the flow ended with "the CLI finished but no token appeared". *Fixed on `build-never-sinks`: the OAuth-error shape is recognized, Enter is pressed for the person, the fresh URL is scraped and offered with an honest note.*
2. **Everything rides one Docker volume.** `docker compose down -v` — or a lost disk — is total loss. The *Backup and restore* milestone below is the verb; until it lands, the wiki should say plainly which volumes hold the data and that `-v` destroys them.
3. **Plain HTTP on the tailnet.** The documented sharing path is `100.x.y.z:7070` in the clear. `tailscale serve` is the free fix (stage A of *Overmind in your pocket*); its verification should jump ahead of the rest of that milestone.
4. **The logs say almost nothing.** Two startup lines, then errors only — no timestamps, no run lifecycle. When the sign-in stuck, `docker compose logs` had nothing to tell. The sign-in flow now narrates itself; the rest of the server deserves the same: timestamped lifecycle lines (task started, agent spawned, turn finished, cost recorded) — one focused PR.
5. **Updating is ambiguous while the compose declares both `image:` and `build:`.** A friend's `docker compose pull` did not visibly land the new version (a local `up --build` had claimed the `latest` tag; Compose's behavior around buildable services varies) and the fix was "delete everything and redownload" — a sledgehammer nobody should need. Split the worlds: the default `docker-compose.yml` carries only the published image (the installer's experience), a `docker-compose.build.yml` override carries `build: .` for developers; document `docker compose up -d --pull always` as the one update command. *Fixed on `compose-is-the-installers`: the default file names only the image, `docker-compose.build.yml` carries `build:` (tagged `overmind:local`), and the compose file rides every release as an asset.*
6. **Install is still "clone the repo or copy the compose" — and it assumes `docker` exists.** The Quickstart's first word is `git clone`; nothing says what provides Docker per OS (asked by the owner himself, 28 Aug). One file and one command is the honest target: publish `docker-compose.yml` as a release asset, a three-line wiki page per OS that OPENS with the prerequisite — Linux: the docker engine package; macOS: Docker Desktop or, terminal-only, Colima (`brew install colima docker docker-compose`, `colima start`); Windows: Docker Desktop over WSL2 — then download, `docker compose up -d --pull always`, open `localhost:7070`; the per-OS knobs (UID/GID mounts on Linux, TZ display, the tailnet port) named on that page. What no package can absorb — Docker itself, the host clock, an active subscription — the container keeps learning to *detect and say* (0.2.1 says its version; 0.2.2 names a skewed clock). *The asset and the `curl` half landed with 5 (ADR-0043); the per-OS pages remain — and once a release carries the asset, the README's `curl` should move from raw `main` to `releases/latest/download/docker-compose.yml`, so the file people get is the one tested with the image they get.*

## Local models: Overmind off the meter (researched 27 Aug 2026)

The owner's ask: run Overmind's agents on local LLMs — for privacy and to
escape token windows. Research says the road is short, because the design
already leaves it open:

- **The cheap path needs no new code.** Since early 2026 llama.cpp, Ollama
  and LM Studio all speak the **Anthropic Messages API**; the Claude Code CLI
  follows `ANTHROPIC_BASE_URL`. Point the CLI at a local server (or a LiteLLM
  router) and today's Overmind runs unchanged — tools, MCP memory, personas
  and all — with `OVERMIND_ECONOMY` declared. This is the first walk to do.
- **First-class support is one milestone ("local is an economy"):**
  1. `OVERMIND_AGENT_ENV` (or per-model `base_url` in the catalog) so the
     server injects the routing per run instead of the operator exporting it;
  2. local models in the **model catalog**, so the `model` trait per agent
     buys a **mixed fleet** — CEO on Claude, workers on Qwen — via a LiteLLM
     route table (claude-* → Anthropic, qwen-* → llama.cpp);
  3. a third economy kind `local`: no money, no plan windows — the honest
     wording for caps that brake loops but bill nobody;
  4. docs: hardware tiers (below), model picks, the router recipe.
- **Hardware tiers** (researched Aug 2026, M5-generation Macs just announced):
  *Basic* ~€2–3k (Mac Mini/Studio M4-class 64–128GB, or 1× RTX 5090 32GB):
  Qwen3-30B-A3B / gpt-oss-20b class — one agent at a time, good drafts.
  *Normal* ~€5–7k (Mac Studio M5 Max 256GB, or 2× 5090): gpt-oss-120b /
  Qwen3-235B-A22B quantized — a small org's daily driver.
  *Max* ~€15k+ (Mac Studio M5 Ultra 512GB, ~Oct 2026): DeepSeek-class 671B
  at 4-bit, Kimi K2-class 1T at ~2-bit, 5–15 tok/s. Caveat that matters to
  Overmind specifically: agent prompts are long, and unified-memory Macs pay
  it in **prefill**; MoE models and prompt caching are the mitigations.

## How this file is used
Pick the top milestone, write its ADR if it changes a boundary or a contract, open it in the roadmap as `in-progress`, close it the way every milestone was closed — tests, a live walk, the owner's word — and come back here to take the next one. Frictions from use jump the queue.
