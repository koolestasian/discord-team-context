# 0015. Opt-in allowlist of bot authors for `/ask`

- Status: Accepted
- Date: 2026-11-10
- Deciders: maintainer
- Plan reference: §6.1, §7, §11, §13; refines ADR 0007

## Context

Every bot account and every webhook message is stored with `is_bot = 1` (the Discord
mapping sets it from the author's `bot` flag or a webhook id), and `/ask` leaves those
messages out of the model context, including record entries whose title was copied from
one. ADR 0007 and plan §13 state this as "bot messages are never sent".

That rule is right for automated bots such as CI notices and crash digests. They are a
common carrier of injected text, and nobody on the team wrote what they post. It is wrong
for messages that real people send through a bot or a webhook: PluralKit and Tupperbox
proxies, Matrix, Slack or IRC bridges. Those messages are synced, searchable and capturable today, but
invisible to `/ask`, so its answers silently miss them.

## Decision

Add an explicit allowlist, off by default: the `[llm]` key `include_bot_authors`, a list
of Discord ids of bot users or webhooks as decimal strings (the same external id that
`members.external_id` stores). At most 50 entries; each must be a non-zero decimal id
without sign, spaces or leading zeros; duplicates are rejected. Errors name the field and
never echo a value.

In the `/ask` bundle (which also builds catch-up summaries), a message or copied entry
title from an author with `is_bot = 1` is excluded unless that author's external id is on
the list. Listed authors render exactly like people: same line format, display name and
date. Excluded channels, channel scope, URL stripping and citation validation are
unchanged. With the key absent or empty, behaviour is exactly as before.

Search, MCP, the JSON API, export and Discord commands never filtered bots and do not
change. `teamctx run` logs the number of listed authors at start (count only) and
`teamctx doctor` prints the same count when `[llm]` is present.

## Alternatives considered

- **A global `include_bots = true` switch.** Simplest to explain, but too broad: it
  re-admits the automated bots that carry injected text, to fix a problem that involves
  only a few known authors.
- **Detect proxies and bridges heuristically.** No configuration needed, but detection is
  unreliable and fails silently in both directions, which is the wrong failure mode for a
  privacy and injection control.
- **A cargo feature used only by tests.** Keeps the shipped binary unchanged, but tests
  would then not exercise the binary people run, and the feature would still need the same
  code path.

## Consequences

### Good

- Teams that use proxies or bridges get complete `/ask` answers without opening the door
  to every bot.
- The default and the documented privacy statement stay safe; widening is a deliberate,
  per-author, reviewable line in `teamctx.toml`.

### Bad

- A listed author's text reaches the model. If that account relays text from outside the
  team, it can carry injected instructions. The untrusted-content framing and citation
  checks still apply, but the host must list only authors it trusts.
- One more configuration key to document and validate. It cannot be set by environment
  variable or CLI flag; only the file.

### Follow-ups

- `docs/guides/llm.md`, "Bots and bridges".
- Plan §7 and §13 now say "unless listed in `llm.include_bot_authors` (ADR 0015)".
- A live check that a real proxy or webhook author round-trips, with the Discord test
  server (plan §18, M6).
