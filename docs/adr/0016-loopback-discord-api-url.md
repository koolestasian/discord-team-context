# 0016. Loopback-only Discord API address for local testing

- Status: Accepted
- Date: 2026-11-10
- Deciders: maintainer
- Plan reference: §7, §12, §13, §14

## Context

Every live path talks to Discord: `doctor --live`, `run` (REST sync, the gateway and
interaction replies). Testing them needs a real application, a bot token and a server,
which makes end-to-end tests slow to set up, hard to repeat and impossible in CI. Local
emulators of Discord's REST API (v10), its JSON gateway (with resume) and interactions
exist. One setting that points the program at such an emulator lets the whole binary run
against scripted users.

The risk is that a configurable API address could send the bot token to another
machine, for example through a malicious or mistyped configuration file. The product
reads a team's private conversations, so the token must only ever reach Discord or the
local machine (plan §13).

## Decision

Add an optional key, `[discord] api_url = "http://127.0.0.1:4000"`, with the environment
override `TEAMCTX_DISCORD_API_URL`. Absent (the default), the program talks to Discord as
before. Present, it is validated at start-up and accepts only:

- scheme `http` or `https`;
- host `localhost`, an IPv4 address in 127.0.0.0/8, or `[::1]` (not `0.0.0.0`, private
  ranges, IPv4-mapped IPv6 or any other name);
- an explicit port;
- no credentials, query or fragment, and a path that is empty or `/`.

The rule is enforced twice: the configuration parser rejects anything else with a fixed
message that does not echo the value, and `teamctx_discord::address::ApiAddress::new`,
the only way to build the address handed to the connector, refuses non-loopback hosts
itself. A token can therefore only be sent to Discord or to this machine.

When set, the REST client (`twilight-http`) sends every request, including interaction
replies and command registration, to that address, and the gateway shard connects to
`ws://` (or `wss://` for `https`) at the same address. `twilight-gateway` resumes to the
`resume_gateway_url` from `READY`, not to its configured address, and the resume frame
carries the token. After the connection drops, the gateway wrapper therefore rebuilds
the shard with the same session and the configured address as its resume address whenever
`READY` named a different one. `run` and `doctor` print one notice: `using a local
Discord API at <address>; this is not discord.com`. The invite URL printed by `init` still
points at Discord, because it is for people.

Nothing else changes: the program stays read-only towards Discord (ADR 0005), and the
same code and the same binary are used with and without the setting. Tokens used with an
emulator are the emulator's own fake tokens. Results against an emulator do not replace
the manual checks on a real test server (plan §14, S1 and S2).

## Alternatives considered

- **A cargo feature that is only built for tests.** Nothing could be misconfigured in a
  release build, but the shipped binary would then be a different program from the one
  tested end to end, which is the thing these tests are for.
- **Accept any URL.** The simplest option, and useful for a shared test emulator, but a
  malicious or mistyped configuration could send the bot token to any host. Rejected.
- **An HTTP proxy environment variable.** It would not cover the gateway, `twilight-http`
  does not read one, and a proxy sees the token in every request.

## Consequences

### Good

- The whole binary (sync, gateway, interactions, doctor) can run against scripted users
  in tests and in CI, with no Discord account.
- The token cannot leave the machine through this setting, and the notice makes a
  forgotten setting visible.

### Bad

- A second code path to keep safe: the loopback check, the resume pinning and the notice
  are all needed. Tests cover each of them.
- `localhost` is trusted to resolve to the local machine, as with any local tool.
- An emulator can diverge from Discord, so a pass against it proves routing and
  behaviour against its documented API, not against Discord itself.

### Follow-ups

- Tests: `crates/teamctx-discord/tests/api_address.rs` (routing of REST, interaction
  and gateway traffic), the parser tests in `crates/teamctx/src/config.rs`, and the
  process tests in `crates/teamctx/tests/run_cli.rs`.
- Guide: "Testing against a local emulator" in `docs/guides/discord-bot.md`.
