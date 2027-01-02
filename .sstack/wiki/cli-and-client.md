---
summary: The pasokon CLI and shared daemon client: token, Space, retries, limits, exit codes, takeover waiting and run
paths: crates/pasokon/src/cli/**, crates/pasokon/src/client/**, crates/pasokon/tests/cli/**, crates/pasokon/tests/client/**
updated: d7235ed
---

# CLI and client

`pasokon` is the agent-facing command line over the daemon's `/v1/agent/tools/{name}` route. `src/client/` is the shared client used by the CLI and the MCP server: it never prints, chooses exit codes or uses clap
(`crates/pasokon/src/client/mod.rs:1-13`). `src/main.rs` keeps `--version` and `daemon` before clap; everything
else goes to `cli::run`, which parses with clap, prepares one request, and runs a current-thread runtime
(`crates/pasokon/src/main.rs:5-22`, `crates/pasokon/src/cli/run.rs:17-51`). `pasokon run` is picked there too and has
its own runner in `src/cli/script.rs`; its engine is in [codemode](codemode.md). `pasokon mcp` is picked there too and
runs the stdio server in [mcp](mcp.md); `pasokon project sync|setup|start|status|stop` is a `project` group that sends
`project_{sync,setup,start,status,stop}` with `{}` and prints results like Simple commands ([project-sync](project-sync.md), [project-setup-service](project-setup-service.md)). Command names are tool names with
underscores changed to dashes; `Command` flattens `ToolCommand` beside `Tools`, `Run`, `Mcp` and `Project`, and `prepare` takes the tool command in a full
match (`crates/pasokon/src/cli/args/command.rs:38-50`, `crates/pasokon/src/cli/request/prepare.rs:60`). The CLI help test reads
the tool table and fails when a table tool has no command (`crates/pasokon/tests/cli/help.rs`).

## `pasokon tools`

`pasokon tools list`, `pasokon tools search <words...> [--category <name>] [--schema]` and `pasokon tools describe <name>` are
handled in `cli/run.rs` before any client or runtime is made, so they need no daemon, no `daemon.json` and no network
(`crates/pasokon/src/cli/run.rs:26-33`, `crates/pasokon/src/cli/tools.rs:13-35`, `crates/pasokon/src/cli/args/tools.rs`). The
answer comes from `src/catalog/` (`list`, `search`, `describe` over the one tool table; `crates/pasokon/src/catalog/search.rs:63-125`):
blank search words list categories or one category, found tools carry name, category, description, TypeScript signature and
example, `--schema` and `describe` add the cleaned schema, and `describe` accepts `browser_open`, `browser-open` and
`browserOpen`. `--json` prints the answer as one line; plain output prints one `category   tool, ...` line per category, or each
tool as `name (category): description` with the signature, example and two-space-indented schema (blank line between tools);
nothing found prints `No tool matches. These exist:` and the list with exit 0; errors use the usual envelope and exit 1; a
closed stdout exits 1 without panicking.

## Which token and which Space

The agent token comes from `PASOKON_TOKEN` when it is a usable header value, else from the 0600 `daemon.json` in the
data folder (`crates/pasokon/src/client/call.rs:183-188`). The file is opened with `NOFOLLOW` and must be a regular
file owned by us, with no group or other rights, at most 16 KiB (`crates/pasokon/src/client/info.rs:51-82`). Its
`protocol` is checked before the other fields, so a newer daemon says `version_mismatch`; unknown fields are ignored
(`info.rs:84-102`). A missing file or a dead `pid` (`test_kill_process`; "not permitted" counts as not alive) is
`daemon_not_running`, before any connection, because after a crash the port may belong to another program
(`info.rs:112-121`). A link, wrong owner or rights, or broken shape is `backend_failed` "The service information
could not be read.".

The Space is sent as `{id?, env?, cwd?}`: `id` from `--space`, `env` from non-empty `PASOKON_SPACE_ID`, `cwd` from
the current folder when it is UTF-8, and absent parts are left out for the daemon to resolve
(`crates/pasokon/src/client/caller.rs:45-58`). The caller is `{id, label}`: id is the first of `PASOKON_AGENT_ID`,
`ORCA_AGENT_SESSION_ID` or `cli` that the daemon would accept (1 to 128 of `A-Za-z0-9._-`); label is
`PASOKON_AGENT_LABEL` when 1 to 80 characters without control characters, else `Agent`; never a process id
(`caller.rs:33-43`, `caller.rs:60-69`). `agent_with_fallback` takes the fallback and is used by MCP with `mcp-<pid>`;
the CLI keeps `cli`. The agent id stays the same between calls because it holds the writer pen
for 30 seconds and receives a person's note.

## One request and what is tried again

`client/http.rs` opens one loopback TCP connection (5 second connect limit), does a hyper HTTP/1 handshake, sends one
`POST` with one `Host`, one `Authorization: Bearer` and `Content-Type: application/json`, and sends no `Origin`
(`crates/pasokon/src/client/http.rs:53-80`). It reads at most 32 MiB and reports `NotConnected`, `Lost` (after the
request started to go out), `TimedOut`, `TooLarge`, or status and body (`http.rs:82-132`). It uses no proxy, pool,
TLS or redirects, so proxy variables cannot see this traffic. The connection is driven in the same `select`, not a
task that outlives the call: dropping the call closes the socket and the daemon cancels the work and kills a
command (`http.rs:82-109`).

`DaemonClient::call_at` runs one tool and returns `Answer { result, note_waiting }`; `call` is it with no epoch, and `tool`
and `tool_at` return only `result`. `for_space` makes a client with the same agent, lookup and data folder but exactly one
Space id and no env or cwd, which is how a script stays on one Space (`crates/pasokon/src/client/call.rs:68-174`). Both apply the retry rules:

| Outcome | What happens and why |
|---|---|
| 401 | Read `daemon.json` again and retry once with its token; a 401 did nothing, so this is safe for every tool. A second 401 is `backend_failed` "The service refused this command. Try again." (`call.rs:124-133`) |
| `NotConnected` | Read `daemon.json` again; retry once only when `port` or `pid` changed (a restarted daemon), else `daemon_not_running`. At most one more try for both 401 and `NotConnected` together (`call.rs:141-149`) |
| `Lost` / `TimedOut` | Never retried: the click may have happened. `backend_failed` says the action may have happened (`call.rs:151-156`, `crates/pasokon/src/client/error.rs:5-8`) |
| 200 / other | 200 returns `result` and optional boolean `noteWaiting` (missing is false, any other type is `bad_answer`); otherwise `error.code` and `error.message` arrive unchanged, including `sync_too_large`, `sync_failed` and `manifest_invalid`. Any other shape or a too-large answer is `backend_failed` "The service gave an answer pasokon does not understand." (`call.rs:135-140`, `call.rs:195-208`) |

The time limit lives in `crates/pasokon/src/client/limit.rs`: `tool_limit(name, &args)` gives `exec` its own timeout
(60 s when absent) plus 120 s capped at 86,400 s, `project_sync` 720 s, `project_setup` 2400 s, `project_start` 300 s, and every other tool 180 s; the CLI and direct MCP both use it, and
`cli::exec_limit` wraps it for tests. Bodies, tokens and answers stay out of `Debug` and errors:
`DaemonInfo` hides the token and `HttpOutcome` hides the body (`crates/pasokon/src/client/info.rs:34-42`,
`crates/pasokon/src/client/http.rs:37-51`).

## Stdin and output

Text and browser scripts from `-`, and `fs-write` stdin, are read before anything is sent: at most 256 KiB for text and 1 MiB for
`fs-write`, else `file_too_large` "The input is too large."; text must be UTF-8 else `invalid_input`; bytes are kept
exactly including the last newline; `fs-write` sends UTF-8 as text and anything else as base64; a terminal stdin
when content is needed is usage exit 2 (`crates/pasokon/src/cli/input.rs:9-82`).

With `--json`, stdout holds exactly one compact line: the result, or `{"error":{"code","message"}}`
(`crates/pasokon/src/cli/output/print.rs:36-62`). Without it, results are pretty JSON except `fs-read` writes raw
bytes, `exec` sends its two streams to ours, `screenshot` writes a temporary 0600 file beside the target and renames
it (printing path and size; with both `--json` and `--output` the JSON has `path`, `mimeType`, `width`, `height`
instead of `image`), and `{}` prints nothing; errors print `pasokon: <message> (<code>)` on stderr
(`crates/pasokon/src/cli/run.rs:76-146`, `crates/pasokon/src/cli/output/file.rs:36-90`). A successful Simple, FsRead, Exec, Eval or
Screenshot call that reported `noteWaiting` adds one stderr line after all other output, with the same exit code and unchanged stdout, also with
`--json`: `pasokon: a person handed control back with a note. Run "pasokon takeover-status" to read it.` (`crates/pasokon/src/cli/run.rs:149-158`,
`crates/pasokon/tests/cli/note_waiting.rs:30-73`). A text error with code `human_in_control` adds
`Run "pasokon takeover-status" to wait until they hand back.`, but `--json` keeps one error line (`crates/pasokon/src/cli/output/print.rs:60-65`,
`note_waiting.rs:75-110`). A closed stdout ends
quietly with 1. Commands exit 0 on success, 1 on error, and 2 on bad usage with clap's text on stderr even with
`--json`; `--help` and `help` print help on stdout with 0 and no command prints help on stderr with 2
(`crates/pasokon/src/cli/run.rs:54-74`). Without `--json`, `exec` exits like the command, 128 plus the signal, or
124 on time-out, and prints stderr notices for left-out bytes and a time-out; with `--json` it exits 0 whenever the
call worked (`crates/pasokon/src/cli/output/exec.rs:23-71`, `crates/pasokon/src/cli/run.rs:176-187`).

## Browser commands

`browser-open <url> [--new-tab]`, `browser-state [--tab ID]`, `browser-click [<x> <y>] [--selector CSS] [--tab ID]
[--button B] [--count N]`, `browser-type <text|-> [--selector CSS] [--tab ID] [--clear] [--submit]` and
`browser-eval <script|-> [--tab ID]` map to their tools with a 180 s limit; options left out stay out of the JSON
(`crates/pasokon/src/cli/args/browser.rs:1-75`, `crates/pasokon/src/cli/request/browser.rs:1-82`). `browser-click`
needs `--selector` or both `x` and `y`; anything else is usage exit 2 "browser-click needs --selector or x and y", and
coordinates may be negative or fractional (`request/browser.rs:31-56`). `browser-type` and `browser-eval` read `-`
through `read_text` and take values that start with a hyphen (`request/browser.rs:58-82`). A thrown script answers
`{"error": "<text>"}`; `browser-eval` prints it like any result and exits 1 with or without `--json`, while a value
exits 0 (`crates/pasokon/src/cli/run.rs:116-127`).

## Waiting for a person

The waiting logic lives in `client/takeover.rs` and prints nothing; the CLI prints "Waiting for a person." on stderr
itself before calling it (`crates/pasokon/src/cli/run.rs:136-137`, `crates/pasokon/src/cli/script.rs:161` carries
the CLI callback for scripts). `request_human` sends the request once; while the answer is `waiting` or `human_in_control` it
calls `takeover_status` with 45 s until `agent_in_control` or an error, pausing 1 s when an answer came back in under
1 s (`crates/pasokon/src/client/takeover.rs:15-41`). `--once` stops after the first answer; a killed CLI leaves the
request, and `takeover-status` picks it up, as both the help and tests say. A cut or timed-out **status** call may be
asked again up to 3 times in a row, 1 s apart: asking is harmless because it only reads state, but a note is handed
out once, so if the answer carrying a note was the one cut off that note is lost (`crates/pasokon/src/client/takeover.rs:47-65`). The help text
of `type-text`, `exec`, `fs-write`, `request-human-takeover`,
`browser-type` and `browser-eval` says other programs of this user can see arguments, so secrets go through stdin;
`browser-open` says other programs can see arguments (`crates/pasokon/src/cli/args/command.rs:44`, `command.rs:89`,
`command.rs:95`, `command.rs:98`, `command.rs:107`, `command.rs:110`, `command.rs:119`). The help of `type-text` and
`press-key` says: put `--` before text that looks like an option, such as `-h` (`command.rs:89`, `command.rs:92`).

## `pasokon run`

`pasokon run <file>`, `pasokon run -` and `pasokon run -e '<script>'` take exactly one script source (else usage exit
2); `--timeout` is 1 to 300 seconds and `--out-dir` must exist and be a folder, checked before the run
(`crates/pasokon/src/cli/args/run.rs`, `src/cli/script.rs:27`). The script is read before anything is sent: over
64 KiB is `file_too_large`, not UTF-8 is `invalid_input`. stdout is only the report (pretty, or one line with
`--json`), exit 0 when `ok` else 1; pre-run failures are report errors too. With `--out-dir` pictures become
`pasokon-<n>.jpg`, mode 0600, through a temporary file and rename, taking the next free number and never overwriting;
each written picture gets `path` in the report, and a write failure still prints the report, one stderr line and exit
1 (`crates/pasokon/src/cli/output/file.rs:118`). SIGINT and SIGTERM cancel the run, print the report with `cancelled`
and exit 130 or 143; a second signal exits at once (`script.rs:129-166`). When the report has `noteWaiting`,
`pasokon run` prints `pasokon: a person handed control back with a note. Run "pasokon takeover-status" to read it.`
on stderr after the report, using the same `note_line` helper in `crates/pasokon/src/cli/run.rs:149-158`; stdout and
exit codes do not change. The script engine, limits and report are in [codemode](codemode.md). The help says other
programs of this user can see arguments, so put secrets in a file or stdin, and shows one example.

## `pasokon doctor`

`pasokon doctor [--json]` checks the program, PATH, service, Docker, memory, desktop image and script engine without a running service, Cua object, writes or files; see [setup-and-doctor](setup-and-doctor.md).
