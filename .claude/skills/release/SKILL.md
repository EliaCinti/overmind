---
name: release
description: Cut an Overmind release — CHANGELOG entry, workspace version, git tag, GHCR multi-arch image, GitHub Release. Use when asked to release, cut a version, tag vX.Y.Z, or publish a new Overmind image.
---

# Releasing Overmind

A release **is** a tag. The workflow does the rest.

## Order matters

1. **CHANGELOG first.** Move `[Unreleased]` entries under a new `[X.Y.Z]`
   heading with the date. These become the GitHub Release notes verbatim —
   read them as a person would.
2. **`Cargo.toml` workspace version matches** `X.Y.Z`. Commit both together.
3. The checks green (skill `pre-pr`), on `main`, merged through a PR.
4. Tag and push:

```sh
git tag vX.Y.Z
git push --tags
```

## What the workflow does

Builds the multi-arch image, pushes it to `ghcr.io/eliacinti/overmind`, and
publishes the GitHub Release with that CHANGELOG entry as its notes.

## Checks after the tag

- The GHCR package shows **both** `linux/amd64` and `linux/arm64`.
- The Release exists and its notes are the changelog entry, not empty.
- `docker compose up -d --pull always` pulls the new tag cleanly.

If the workflow fails after the tag is pushed, delete the tag remotely
(`git push --delete origin vX.Y.Z`), fix, re-tag. A half-published release is
worse than a late one.
