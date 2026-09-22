---
name: pre-pr
description: What every Overmind PR passes before it is opened — the CI checks, /code-review, /security-review, the PR body — plus the branch and commit conventions. Use when about to open a pull request, commit a change, name a branch, or when asked whether a change is ready to ship.
---

# Before a PR is opened — every PR, no exceptions

## 1. The checks, green

```sh
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings   # unwrap_used = deny outside tests
cargo test --workspace
cd web && npm run lint && npm run build
```

Image, when the diff touches it:

```sh
docker compose -f docker-compose.yml -f docker-compose.build.yml build
IMAGE=overmind:local bash .github/scripts/container-smoke.sh
```

These are exactly CI's (`.github/workflows/ci.yml`). Do not invent other
checks; do not skip these.

## 2. `/code-review` at `medium`

On the branch, or `/code-review <PR#>` once the PR exists. Every verified
finding is either **fixed in a commit of its own** or **written down** — in the
PR body, or in `docs/NEXT.md` when it is a debt. Never silently dropped.

> The first compose split lost a `name:` and a tracked override this way; the
> review found both.

`/code-review ultra` is for release-grade PRs and is the owner's call.

## 3. `/security-review` — when the diff touches

the door (`auth.rs`, `governance.rs`), the cage (`sandbox.rs`, `landlock.rs`),
credentials (`claude_auth.rs`, `scrub_secrets`), the audit chain, the compose,
the image, or anything that moves data in or out of `/data` (backup, export,
attachments).

## 4. The PR body says the reviews ran and what came of them.

---

# Branches and commits

- `main` is protected. Branch (`feat/…`, `fix/…`, `docs/…` — or a name that
  says what the change *is*), open a focused PR, **never merge it yourself**.
- A commit title is a sentence that says what changed and why it matters
  (`A token the CLI printed is a token the flow keeps`); a `docs(next): …` or
  `fix: …` prefix when the change is that plain. The body carries the story.
- Every change a person can notice gets a line in `CHANGELOG.md` under
  `[Unreleased]`, in the changelog's voice (bold claim, then the reason).
- Milestone status lives in `docs/ROADMAP.md`; frictions and debts in
  `docs/NEXT.md`. Keep all three true — they are read, not archived.

# If a boundary, a contract or a default changed

An ADR in `docs/adr/` comes **first** (copy `0000-template.md`, next number,
link it from the roadmap entry). Code follows the ADR, never the other way
round. A change to the door, the cage, credentials, the audit chain or any
path out of `/data` also updates `docs/THREAT-MODEL.md` and the test that
holds the claim.
