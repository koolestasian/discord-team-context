# Discord test bot setup

Use a throwaway server with fictional messages for the live spikes S1 and S2. `init` and
`doctor` run **offline**; `doctor --live` and `run` talk to Discord (read-only). None of
the live paths has been verified against a real server yet, so US-1 is not established.

## 1. Create a private test application

1. Create a throwaway Discord server. In Discord's Advanced settings, enable Developer
   Mode, then copy that server's ID. Keep real team history out of test fixtures.
2. Open the [Developer Portal](https://discord.com/developers/applications), create an
   application, and copy its Application ID from General Information.
3. On the Bot page, disable **Public Bot**, and enable **Message Content Intent**.
   Leave Presence and Server Members intents off; they are not required by this plan.
4. Create/reset the bot token and save it directly to a password manager. Do not paste
   it into this repository, chat, a command argument, a screenshot, or a committed file.
   The token is different from the Application ID and from the OAuth client secret.

The connector will request GUILDS, GUILD_MESSAGES and MESSAGE_CONTENT. Reaction capture
is off by default; enabling it later also needs GUILD_MESSAGE_REACTIONS. Privileged
intents must be enabled in the portal as well as requested by the connector.
See [Discord's gateway documentation](https://docs.discord.com/developers/events/gateway#privileged-intents).

## 2. Prepare a config and invite

Run this with your application/server IDs in place of the words in angle brackets:

```text
cargo run -p teamctx -- init --application-id <application-id> --guild-id <server-id>
```

The command prints a TOML template and a commented invite URL; it writes no files.
Save the template as `teamctx.toml` **outside the repository**, or use a local ignored
config path. It contains only environment variable names, never credential values.
The default bind is `127.0.0.1:7420`, timezone UTC, backfill 90 days, recheck window
48 hours, retention unlimited, reaction capture disabled and LLM support disabled.
Use `--timezone America/Toronto` (or your timezone) when generating the template.
Timezone database lookup and complete URL parsing are not implemented in the offline
checker yet; the generated default does not require either a public URL or an LLM.

Before opening the invite, agree with the server owner on what is copied and who can
access it. The link requests **bot** and **applications.commands** scopes and exactly
**View Channels (1024) + Read Message History (65536) = 66560** permissions. It is locked
to the selected test guild. Do not add Send Messages, Add Reactions, Administrator,
Manage Messages or moderation permissions. Interaction replies without Send Messages
are a live spike acceptance check, not something offline tests establish.

Open the URL yourself and authorize it in the throwaway server. Check the bot's roles
and each test channel: everyone permissions, all bot roles, channel role overwrites,
then a member-specific bot overwrite affect its effective access. A deny on one role
can be outweighed by an allow on another role. Threads inherit their parent channel's
read permissions; private-thread membership is an additional condition. Categories
sync overwrites rather than adding a second overwrite layer.
See [Discord permissions](https://docs.discord.com/developers/topics/permissions) and
[OAuth bot authorization](https://docs.discord.com/developers/topics/oauth2#bot-authorization-flow).

## 3. Set credentials without echoing them

PowerShell 7, in the terminal that will launch the live checks:

```powershell
$env:TEAMCTX_TEST_DISCORD_TOKEN = Read-Host 'Test bot token' -MaskInput
$env:TEAMCTX_TEST_GUILD_ID = Read-Host 'Test server ID'
$env:TEAMCTX_DISCORD_TOKEN = $env:TEAMCTX_TEST_DISCORD_TOKEN
```

In Windows PowerShell 5.1, use a secure prompt instead:

```powershell
$testBotSecret = Read-Host 'Test bot token' -AsSecureString
$testBotCredential = [pscredential]::new('test-bot', $testBotSecret)
$env:TEAMCTX_TEST_DISCORD_TOKEN = $testBotCredential.GetNetworkCredential().Password
$env:TEAMCTX_TEST_GUILD_ID = Read-Host 'Test server ID'
$env:TEAMCTX_DISCORD_TOKEN = $env:TEAMCTX_TEST_DISCORD_TOKEN
Remove-Variable testBotSecret, testBotCredential
```

For bash:

```bash
read -rs -p 'Test bot token: ' TEAMCTX_TEST_DISCORD_TOKEN; printf '\n'
export TEAMCTX_TEST_DISCORD_TOKEN
read -r -p 'Test server ID: ' TEAMCTX_TEST_GUILD_ID
export TEAMCTX_TEST_GUILD_ID
export TEAMCTX_DISCORD_TOKEN="$TEAMCTX_TEST_DISCORD_TOKEN"
```

These variables last only for that shell and its children. Launch the build/live test
session from that shell so it inherits them. Do not use a literal token in shell
commands or enable command tracing. A different already-running app cannot see newly
set process variables. The build gate checks TEST names; runtime config uses
`discord.token_env` (default TEAMCTX_DISCORD_TOKEN).

`secrets.env` is not loaded automatically in this build. If such a file exists, the
offline checker rejects symlinks/nonregular files and on Unix requires mode 0600.
On Windows it reports that ACL validation is not implemented; restrict access to the
host account. Environment-only setup avoids storing a token in a file.

## 4. Run the offline doctor

```text
cargo run -p teamctx -- doctor --config <path-to-teamctx.toml>
```

A zero exit means the offline config checks passed and a nonempty token variable is
present. Output never includes the token. It explicitly lists live checks that were
not performed. No server permissions or bot settings are changed by this command.
The live S1/S2 spikes still need to verify token validity, guild/channel/thread access,
edits/deletes and ephemeral interaction replies. Do not use this build with real team
history before those tests and the team privacy agreement.

## 5. Live checks and the host (not yet verified on a real server)

```text
cargo run -p teamctx -- doctor --live --config <path-to-teamctx.toml>
```

After the offline checks it makes five read-only requests: the bot user, the
application (Message Content intent flag), the guild, the bot's member object and the
channel list. It prints which text, announcement and forum channels the bot can read
after channel overwrites, warns about permissions beyond 66560 or Administrator, and
exits 0 only when the intent is enabled and at least one channel is readable. Channel
names are printed escaped. It cannot see private-thread membership.

```text
cargo run -p teamctx -- run --config <path-to-teamctx.toml> --db <path-to-teamctx.db>
```

`run` refuses to start, before any network call, when the token variable is empty,
`server.timezone` is a named zone (use `UTC` or an offset such as `-05:00` for now),
reaction capture is enabled, or `secrets.env` is not owner-only. Then it serves `/mcp`,
`/api/v1` and `/healthz` on `server.bind`, connects one gateway shard with GUILDS,
GUILD_MESSAGES and MESSAGE_CONTENT, and syncs: discovery and catch-up on start and after
every reconnect, backfill in the background. `GET /api/v1/status` shows the gateway state,
the last event, sync runs and each channel's cursor. A gateway close 4014 means the
Message Content intent is off in the Developer Portal; `run` keeps serving the stored
record and reports the problem in the status. Stop it with Ctrl-C (or SIGTERM): it
finishes HTTP requests, closes the gateway, writes queued events and checkpoints the
database before exiting 0. Create access tokens with `teamctx token create NAME --db`
pointing at the same database.

## 6. Commands in Discord (not yet verified on a real server)

On `READY`, `run` registers its commands for the configured server with one bulk
overwrite (guild commands appear at once). If the invite lacked the
`applications.commands` scope, the log says the commands could not be registered; invite
the bot again with the URL from `init`. Global registration is not available yet.

| Where | Command | What it does |
|---|---|---|
| Message menu (Apps) | Mark as decision / Mark as question | Records the message; the title is copied from it |
| Message menu (Apps) | Mark as task | Opens a form with an optional owner and due date, then records it |
| Slash | `/decide text [replaces]` | Records a decision; `replaces:D-12` supersedes that one |
| Slash | `/decisions [topic] [include_superseded]` | Current decisions, with author, date and jump link |
| Slash | `/todo add text [owner] [due]` · `/todo list [owner] [status]` · `/todo done id` | Tasks |
| Slash | `/question text` · `/answer id message_link` | Open questions and their answers |
| Slash | `/catchup [since]` | Record changes, busiest channels and mentions of you since your last catch-up (at most 14 days) |
| Slash | `/search query [channel] [author]` | Messages, with the query syntax of `teamctx search` |
| Slash | `/teamctx status` | Gateway and sync state of the host |

Replies are visible only to the person who ran the command unless they pass
`public:true`. A reply only shows messages and copied titles from channels that person can
read in Discord; a public reply only shows what `@everyone` can read. Due and "since"
dates use `server.timezone`. With `[llm]` configured, `/ask question` and
`/catchup summarize:true` use the optional model pipeline; see [LLM setup](llm.md).
Without it neither `/ask` nor the summary option is registered.

### Spike S2: replies without Send Messages (manual)

The bot is invited without Send Messages. Discord's documentation does not say in so
many words that interaction replies work without it, and no test here can check it, so
check it by hand on the throwaway server before trusting the setup:

1. Invite the bot with the URL from `init` (66560 only) and start `run`.
2. In a channel where the bot's role has View Channels and Read Message History but
   **not** Send Messages (check the channel's permission overwrites), right-click a
   message, choose **Apps → Mark as decision**. Expected: a reply visible only to you that
   starts "Recorded as a decision".
3. Run `/decisions` (ephemeral) and `/decisions public:true` (visible to the channel), and
   `/catchup` (shows "thinking", then the result: a deferred reply that is edited).
4. Run **Apps → Mark as task**, fill in the form and submit it.
5. Record the result in `docs/research/S2.md`: what worked, the Discord client and
   platform, and the date. If any step fails with "Missing Permissions", stop and
   revisit ADR 0005 with the maintainer before changing the invite.

## Testing against a local emulator

For automated end-to-end tests, `[discord] api_url` (or `TEAMCTX_DISCORD_API_URL`) points
`teamctx run` and `teamctx doctor --live` at a local program that imitates Discord instead
of discord.com:

```toml
[discord]
api_url = "http://127.0.0.1:4000"
```

- It is for loopback addresses only: `localhost`, an IPv4 address in `127.0.0.0/8` or
  `[::1]`, with an explicit port, `http` or `https`, and nothing after the port. Anything
  else is refused at start-up, so a real bot token can only ever be sent to discord.com or
  to the same machine. See [ADR 0016](../adr/0016-loopback-discord-api-url.md).
- With it set, REST calls (sync, command registration, interaction replies), the gateway
  connection and its resumes all go to that address, and `run` and `doctor` print `using a
  local Discord API at <address>; this is not discord.com`. The invite URL from `init` still
  points at Discord.
- The emulator must speak Discord's REST API v10 and the JSON gateway (identify, heartbeat,
  resume) and interactions. Use the emulator's own fake bot token and application, never a
  real token.
- Passing against an emulator shows how teamctx behaves against that emulator's reading of
  the API. It does not replace the checks on a real test server in sections 5 and 6, which
  must still be done before a release.

## If a token leaks

Reset it on the Bot page, replace the process environment value and restart the process
using it. Remove the token from any local files; resetting it is necessary even if a
leaked copy was deleted.

## Configuration precedence

Explicit flags override the following environment variables, which override the TOML
file, which overrides defaults. `--config` selects the file; a missing explicit file is
an error. Without it, `teamctx.toml` is read only if present. Unknown fields are rejected.

| Environment variable | TOML field |
|---|---|
| TEAMCTX_BIND | server.bind |
| TEAMCTX_PUBLIC_URL | server.public_url |
| TEAMCTX_TIMEZONE | server.timezone |
| TEAMCTX_GUILD_ID | discord.guild_id |
| TEAMCTX_TOKEN_ENV | discord.token_env |
| TEAMCTX_DISCORD_API_URL | discord.api_url (loopback only; see "Testing against a local emulator") |
| TEAMCTX_INCLUDE_CHANNELS / TEAMCTX_EXCLUDE_CHANNELS | discord.include_channels / exclude_channels (comma-separated) |
| TEAMCTX_REACTION_CAPTURE / TEAMCTX_DECISION_EMOJI | discord.reaction_capture.enabled / decision |
| TEAMCTX_BACKFILL_DAYS / TEAMCTX_RECHECK_WINDOW_HOURS | sync.backfill_days / recheck_window_hours |
| TEAMCTX_RETENTION_MAX_AGE_DAYS | retention.max_age_days |
| TEAMCTX_LLM_PROVIDER / TEAMCTX_LLM_BASE_URL / TEAMCTX_LLM_MODEL | llm.provider / base_url / model |
| TEAMCTX_LLM_KEY_ENV | llm.api_key_env |
| TEAMCTX_LLM_MAX_QUESTIONS_PER_MEMBER_PER_HOUR | llm.max_questions_per_member_per_hour |
| TEAMCTX_LLM_MAX_TOKENS_PER_DAY | llm.max_tokens_per_day |

`--help` lists supported CLI overrides. IDs are positive decimal strings, arrays are
channel names without `#`, and the denylist wins over the allowlist. An empty allowlist
includes every supported channel the bot can read. LLM support is off when `[llm]` is
absent; enabling it sends retrieved chat excerpts to the configured provider and requires
explicit model/base URL configuration. `init` and `doctor` never call the model;
`run` calls it only for `/ask`, `/catchup summarize:true` or `POST /api/v1/ask`.
