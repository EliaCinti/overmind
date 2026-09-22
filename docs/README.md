# docs/

Every `.md` in this repository lives here, and **its name says what kind of
document it is**.

| Shape | What it is |
|---|---|
| `NAME.md` — uppercase, no date | a **living** document: ARCHITECTURE, ROADMAP, NEXT, UX, THREAT-MODEL… |
| `adr/NNNN-slug.md` | a **decision**: what was decided, why, what was rejected |
| `plans/YYYY-MM-DD-slug.md` | an approved **plan**, written before the code |
| `analysis/YYYY-MM-DD-slug.md` | an **analysis**, audit or investigation |

One rule: **if it stays true it is uppercase and undated; if it is a photograph
of a moment, the date comes first.**

Everything else follows from that:

- A living document is **updated**, never archived. One that has gone false is
  a bug, not history.
- An ADR is **never rewritten**. A decision that turned out wrong is superseded
  by a new ADR; the old one stays, saying what was believed at the time.
- A plan or an analysis is **never updated** — that is what the date is for. If
  it produced a durable truth, that truth moves into a living document or an
  ADR, and the dated file remains as the trace of how it was reached.

Slugs are lowercase with dashes.
