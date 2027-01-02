---
summary: The Orca plugin worker: daemon child, state, workspaces, requests, viewer pointer, hook and attention
paths: plugin/orca-plugin.json, plugin/src/worker/**, plugin/src/ui/panel/index.html, plugin/src/ui/tab/index.html
updated: 9140eac
---

# Orca worker

The real plugin lives at `plugin/`: `plugin/orca-plugin.json` and `plugin/src/worker/`. It starts the
`pasokon daemon` as a child, holds its operator token in memory, maps the daemon's snapshot to the
contract, and answers the UI's requests. The four real pages are `plugin/src/ui/panel/index.html` and
`plugin/src/ui/tab/index.html` with their `main.ts`; the UI contract stays in `plugin/src/protocol.ts` and `vault-protocol.ts`.

## Parts

| File | Job |
|---|---|
| `src/worker/main.ts` | builds the parts, wires events, timers and recheck |
| `src/worker/deps.ts` | the real clock, timers, spawn, streaming HTTP, files and `pbcopy` |
| `src/worker/page-key.ts` | the page key at worker start, its secret write and retries, and its constant-time check |
| `src/worker/within.ts` | one promise time limit through the worker clock, shared by secrets and the page key |
| `src/worker/http.ts` | the real loopback JSON request and streaming response |
| `src/worker/posts.ts` and `viewer/agent.ts` | the only `orca.panels.post` call, its budget with agent lists; the agent pointer sender and its gap |
| `src/worker/sidecar/{find,process,supervisor}.ts` | find the binary; one run and its pipes; discovery, back-off, connection |
| `src/worker/daemon/{client,errors,watch}.ts` | operator requests; error table; the 25 s long poll |
| `src/worker/state/{map,project,health,publisher}.ts` | wire to contract and project mapping (pure); checks and `health.state` (pure); `rev` and posting |
| `src/worker/workspaces/{list,sync}.ts` | local workspaces, focus, sync and removal |
| `src/worker/requests/register.ts` and `{spaces,lease,setup,tab,later,project,viewer,clipboard,external,logs,vault}.ts` | every contract request in one Record |
| `src/worker/requests/page-guard.ts` | the one page-key wrapper and the list of guarded requests |
| `src/worker/remote/store.ts` | the saved remote tokens: one `remoteTokens` secret, 3 s limits through `within`, one promise queue |
| `src/worker/remote/tokens.ts` | sends saved remote tokens after each service start and cleans up removed ones |
| `src/worker/vault/{index-format,store,addresses,check-draft,secret-fields,vault,load,retry,cleanup,context,snapshot,view,save,delete,left-over,workspace-sync}.ts` | the saved index and `orca.secrets` through `within`; address and draft rules; the queue, start retries, unfinished rows, saves, deletes, leftOver and Snapshot rev/leftOver |
| `src/worker/requests/clipboard.ts` | the Mac <-> desktop clipboard requests: `{}` posted, `{bytes}` checked, 30 s limit |
| `src/worker/requests/logs.ts` | `space.logs`: GET `/spaces/<encoded>/logs` with the default limit, `lines`/`truncated` checked, only those returned, lines never logged |
| `src/worker/requests/external.ts` | the external viewer link: `{}` posted, one-time loopback URL and expiry checked, URL never logged |
| `src/worker/viewer/records.ts` | daemon viewer stream bytes to records, including agent actions (pure) |
| `src/worker/viewer/stream.ts` | one open viewer stream: head, records, agent actions, end and abort |
| `src/worker/viewer/{slot,hold,ends,keys}.ts` | the one viewer slot and its failure hold; end words and errors; key requests |
| `src/worker/viewer/frames.ts` | a daemon frame to a posted `Frame`: seq, base64 and key-frame recovery |
| `src/worker/{launch-hook,attention,settings}.ts` | agent env, notifications and status bar, the four settings and the daemon settings body |

`src/worker/testing/` has the fake daemon (a real loopback HTTP server with viewer routes and streaming replies), the fake child script used by process tests, and the rig that mounts the worker over them; its worker puts the page key into a guarded request unless the test writes a `pageKey` of its own, and `keyed: false` puts none. Tests sit beside the code.

## What the code does not show

- **Why a status bar item.** Orca stops an idle plugin worker when nothing is waiting for it. With a status bar item in the manifest, Orca keeps the worker running while the plugin is enabled, and the worker holds the daemon that agents are using. Without it the daemon would stop under them.
  The item is also the place the person sees that an agent needs them.
- **The empty-list rule.** `POST /workspaces/sync` carries `complete` only when Orca's `workspace.list` answer is not truncated **and has at least one row in the whole answer**. Orca may answer while it is still loading; a wrong `complete: true` makes the daemon mark every Space's workspace as removed. A failed list sends nothing, and the last good list is sent again whenever the daemon becomes ready.
  An older list answer is dropped and syncs go one at a time, because a complete sync without a workspace takes its computer's binding away for good.
- **No signal on stop.** On deactivate the worker closes the daemon's stdin and waits up to 35 s. It never calls `kill`: a second signal during shutdown exits the daemon at once, and that can drop a desktop that is being created or lose saved state. The stdin EOF is the daemon's own ordered close.
  Orca may stop waiting after 2 s, but the close request has already been delivered.
- **`workspace.open` first.** `editor.open` on a workspace that is not showing answers `{opened: true}` and loads nothing. `tab.open` therefore writes the `.pasokon` file, opens the workspace, and only then asks the editor to open the relative path `.pasokon/<id>.pasokon`.
- **The daemon child.** The first stdout line must arrive within 60 s and be at most 64 KiB; stderr is always drained (or a full pipe blocks the daemon) with at most 20 lines per 10 s reaching `orca.log`.
  A wrong protocol or version stops the child and is not restarted by itself; `setup.recheck` tries once more. A missing binary is looked for every 30 s. Lost runs retry after 1, 2, 5, 10, 30, 30 s; being ready for 60 s resets that to 1 s.
  Each start has a new run number, so late lines, polls and answers of an old run are dropped. A start that never gets a first line (exit, timeout, broken line, bad port or token, or a spawn that throws) becomes `failed` with "The pasokon service did not start." instead of staying `checking`.
- **One token, never written down.** The operator token is only in the `Authorization` header during a request and in the ready line read from stdout. It is never logged, posted, stored or placed in a failure message.
- **`rev` and joining posts.** `rev` starts at the worker's clock so a restarted worker is still ahead
  of what a UI frame holds, and rises by one only when a Snapshot is posted. A full change coalesces
  to one post per 500 ms with the newest state kept; a lease change posts at once only while fewer
  than 20 state posts lie in the last 10 s, else it takes the normal 500 ms gap; a change to only
  `lastActiveAt` or `lastActionAt` posts at most once per 30 s. `state.get` flushes a pending post
  first, and `viewer.heartbeat` answers the last posted rev with `live` when the id is the slot's,
  else `gone`.
- **Health is careful with input.** `checking` is only before the first result and while rechecking after `blocked`; a routine recheck never leaves `ok`. Docker failing on the first snapshot blocks at once; once `ok`, a Docker failure blocks only after 12 s. A failed PATH check shows but never blocks.
  The sidecar check can be `missing` (with the install command), `wrong`, or the daemon's own message.
- **Rechecking.** `setup.recheck` asks for a fresh sidecar attempt, a workspace list, a PATH check and a forced snapshot; its request answers at once and `health.state` stays `checking` until they return.
- **`.pasokon` files.** `tab.open` checks `.pasokon` and both files with `lstat` before writing anything: a symlink, directory or other file answers `backend_failed`; equal content is not rewritten.
- **Requests never wait.** While the daemon is not ready, daemon requests answer `not_ready` at once instead of queueing. Every handler goes through one wrapper that turns any throw into `backend_failed` and logs only the request's name.
- **The project requests.** `project.run`, `project.output` and `project.port` check their input strictly (and `project.run`'s `workspaceId` per op), answer `not_ready` before a ready daemon and never log input or output. `project.run` posts `/spaces/<encoded>/project/run` with `{ op, workspace }` in 30 s: for `sync` and `setup` it looks up the local workspace, refreshes the workspace list once, waiting 3 s at most, and looks again before `no_local_workspace`, and the other ops send `workspace: null`. `project.output` gets `/spaces/<encoded>/project/output` and accepts only the same `{ lines, truncated }` answer as `space.logs` through the shared `linesAnswer` check (`requests/input.ts`), else `backend_failed`. `project.port` puts `/spaces/<encoded>/port` with `{ port }` in 40 s. Both limits are longer than the service’s own longest, so that its answer is not lost. A failed `ClientAnswer` carries `daemonCode` (the service envelope's code text or null, never logged or shown); `human_in_control` becomes `human_in_control` with the service's message only here, by that code, while every other request keeps `space_busy`. The service's `project` field maps in `state/project.ts` to the contract's `Project` field by field plus `port` from `hostPort` (null when absent or not a finite whole number); an unknown job step is `checking`, an unknown failure code is `backend_failed` with its message, an unknown manifest kind is null, and other bad numbers are null (`done`, `total`, `previewPort`, `port`) or 0 (`at`, `files`, `bytes`, `startedAt`). The six `credential.*` requests work on the vault: see [vault](vault.md).
- **Agents and people.** `agent.launch.before` reads only cached workspaces and spaces: a local
  workspace with a bound Space gets `PASOKON_SPACE_ID` and a cleaned `PASOKON_AGENT_LABEL` (at most 80
  characters, no control characters), and the command is never changed. One `notifications.show` per
  Space request epoch uses the Space's name only, never the reason, and the status bar changes to
  "Pasokon: needs you" until no Space waits. It covers only agents launched in an Orca terminal; other
  agents find their computer by folder.
- **Updates, restart and doctor.** A newly installed `pasokon` program shows on the `sidecar` row with
  a "Restart service" action while `health.state` stays ok; `setup.run` starts `supervisor.restart()`,
  which waits for the old child to end before a new attempt. `pasokon doctor --json` supplies the
  `memory` and `image` rows after Docker; see [setup-and-doctor](setup-and-doctor.md).
- **The clipboard.** `clipboard.send` and `clipboard.fetch` check `spaceId`, answer `not_ready` before
  the daemon is ready, else post `{}` to `/spaces/<id>/clipboard/send` or `/fetch` with a 30 s limit.
  Only a whole `bytes` of 0 or more is accepted, else `backend_failed`; only `{ bytes }` is returned,
  so text never enters the worker, the page, a log or a post. `state/map.ts` sets `can.clipboard`
  true, so the tab's Clipboard menu shows both items for a person in control; the fake daemon has both routes.
- **Computer logs.** `space.logs` needs the page key, checks `spaceId`, answers `not_ready` before the daemon is ready, else gets
  `/spaces/<encoded>/logs` with the default time limit. A body is accepted only when `lines` is an array of strings and
  `truncated` is a boolean, else `backend_failed`; daemon errors pass on, only `{ lines, truncated }` is returned (extra
  fields are dropped), and log lines are never logged.
- **The external viewer link.** `external.prepare` checks `spaceId`, answers `not_ready` before the daemon is ready, else posts `{}` to `/spaces/<id>/external` with a 30 s limit. It accepts only a URL matching `^http://127\.0\.0\.1:<daemon port>/x/[0-9a-f]{64}$` and a whole non-negative `expiresAt`, else `backend_failed`; only `{ url, expiresAt }` is returned and the URL is never logged or put in an error. `state/map.ts` and `testing/wire.ts` set `can.externalViewer` true; the rest is in [external-viewer](external-viewer.md).
- **Remote tokens.** `space.create` needs the page key before anything else. With `source.kind: 'remote'` it trims the address and token and refuses either empty; it needs a ready service and local workspace, checks `orca.host.call('secrets.protection')` is `os-keyring` within 3 s (else the fixed "cannot keep the token safe" failure), POSTs `/spaces` with `remote: { url, token }` in 45 s, then saves the token; a failed save POSTs delete in 2 s and answers the fixed save failure, or the fixed removal-failed sentence when that delete is refused too. Tokens live only in the one encrypted secret `remoteTokens`, a JSON object of Space id to token (`secrets:own` in the manifest); other text counts as empty. Every read-change-write runs one promise queue at a time; `protected`, `get` and `save` give up after 3 s through the worker clock (a refusal), never log and keep tokens out of errors. On each service run `ready()` forgets which ids were sent and forgets fresh ids (so a computer deleted before any snapshot showed it loses its token then); each snapshot with a remote Space sends its saved token once by `PUT /spaces/<id>/token`, or `{ token: null }` when none is saved, except during a create (its end looks again). An id counts as sent only after an ok answer; a created id counts as sent and fresh. Cleanup keeps the snapshot's remote ids plus fresh ids and starts only when that sorted wanted set changed since the last cleanup, or after `ready()` or a create, so equal snapshots do not read the secret again; a fresh id stops being fresh when a snapshot shows it; cleanup is skipped during a create, `stateSetAside` protects the tokens only in the run that set the file aside, and the secret is deleted when empty. Deactivate stops all sends and writes; answers of an older run change nothing in a new run.
- **Settings and agents.** `idleSuspendMinutes` (1 to 1440, else 30), `mcpMode` (`codemode` or `direct`, else `codemode`),
  `syncMaxMegabytes` (1 to 1024, else 100) and `syncMaxFiles` (1 to 50000, else 5000) are watched together and sent as
  one object in the first line and every PUT; a pending change keeps the latest object, and a change event reads only its
  key. `settingsBody` makes that object for both places, with `syncMaxBytes` = megabytes x 1,048,576 and `syncMaxFiles`. The manifest offers `pasokon mcp` to every agent Orca starts and the setting picks two tools or every tool; a person who added it by hand must remove it or the agent sees it twice.
- **The one viewer slot.** `viewer.open` checks input and daemon readiness, then the worker's own
  Space (unknown or not running is refused before anything is displaced), then whether another
  panel's live viewer holds the slot. Without `takeOver` that answers `viewer_elsewhere`; a viewer
  still opening is not silent. Clear then claim the slot synchronously: a same-panel viewer is
  replaced without `viewer.ended`, another panel's is told `displaced` (message is
  `errorText('viewer_elsewhere')`) or `timed_out` if silent, and its stream is aborted at once. A
  JSON error up to 64 KiB answers through `failureForAnswer` and frees the slot; no `opened` in 20 s
  is `backend_failed`; an aborted request signal frees the slot. Records after `opened` wait for a
  0 ms timer so the answer leaves before the first frame post. Every stream callback checks the
  viewer still holds the slot. A viewer with an id that ended `stream_failed`, `sidecar_lost` or `space_stopped` holds its panel for 3 s (`viewer/hold.ts`): another panel's open without `takeOver` is `viewer_elsewhere`; the same panel, `takeOver`, any accepted open, close of that viewer id, deactivate or the clock clear it; `displaced`, `timed_out`, close and an open without an id leave none.
- **Viewer ends and silence.** `ended` records map `space_stopped` and `stream_failed` as they are,
  `closing` to `sidecar_lost` and `replaced` to `displaced`. A body closing without `ended` is
  `sidecar_lost` when the client has no connection, else `stream_failed`. Losing the daemon posts
  `sidecar_lost` before the blocked Snapshot is rendered, because the UI waits for a Snapshot newer
  than the end. One timer from `heardAt` ends a silent viewer (`viewerSilenceMs`, 7 s) as
  `timed_out`; `viewer.heartbeat` moves `heardAt` and asks for a key frame without waiting for the
  daemon. Deactivate aborts the stream and posts nothing.
- **The post budget.** Orca allows 200 posts per 10 s for the whole plugin and 256 KiB per post, and drops over-limit posts silently. `posts.ts` keeps the last 10 s of frame, other and agent post times (state posts separately): a frame goes only while fewer than 150 frames and fewer than 190 posts of all kinds lie in the window; an agent list with actions also needs fewer than 20 agent posts, an empty list needs only the 190, and both count in the 190 for frames. `viewer.ended` and state posts always go. The publisher asks `mayPostNow` before posting a lease change at once.
- **Agent pointer in the viewer.** `viewer.agent` records go through the same 0 ms queue as frames. `viewer/agent.ts` posts the first list at once, then at most one per 500 ms with moves joined (the later one) and at most 16; an empty list drops what waits, posts at once and a second empty list is not posted; a false `posts.agent` drops the list; every viewer end calls `stop()`. Nothing carries text, a key name or a selector, and nothing is logged.
- **Frames and viewer requests.** A daemon frame becomes a `Frame` with base64 data and a sequence
  that rises only when the frame is posted; after an H.264 frame is dropped, frames are dropped
  until a key frame and one is asked for, while a dropped JPEG is just dropped. Nothing else thins
  H.264. `viewer.input` batches are serialized per viewer with a 10 s limit; a batch whose turn
  comes after its viewer ended answers `viewer_gone` without being sent, and empty batches are sent.
  Key requests are at most one a second and one at a time, failures ignored. Input, positions, keys,
  frames and viewer ids are never logged.
- **Two workspace id shapes.** `workspace.list` and `workspace.changed` name a Git worktree
  `identity:<key>` when Orca knows its identity, while `agent.launch.before` gives the raw
  `<projectId>::<absolute path>` id; folder workspaces use the same `folder:<id>` in both. The hook
  matches an equal id first, then one unique local row with the same `projectId` and exact path on
  either side of the first `::`, so an agent launched in a Git worktree gets `PASOKON_SPACE_ID` too.
  The hook also compares `projectId`, but the daemon compares only the path after the first `::`
  when syncing workspaces, moving a raw-bound Space to the one `identity:` entry with that exact
  path if no Space holds that id yet instead of losing its binding.

## Who may act as the person

- **The page key.** Only our own pages may act as the person. `orca plugin dev request` can call any worker handler from any shell and name any panel id, while pages can read `orca.secrets` and that command cannot, so `page-key.ts` writes a fresh 32-byte hex key to the `pageKey` secret (`PAGE_KEY_SECRET`) at each worker start, and a request that carries it came from our page. Protection is asked first (`secrets.protection` is `os-keyring`, through `within`'s 3 s limit); not protected or a failed write means unavailable. Where the store is not protected it stays so until the next start; a question or write that failed or took too long is tried again after 1 s, 5 s and then every 30 s, so the soft requests close again once the store works. It starts once before requests are registered without holding them up: requests wait for the first attempt at most 3 s, then count as unavailable. `check` answers `ok`, `missing`, `wrong` or `unavailable`, comparing equal lengths with `timingSafeEqual` (other lengths are wrong); absent and null are missing, an empty string and any other type wrong. The key is never logged, posted, in a Snapshot, an answer or an error. `PAGE_KEY_REQUIRED` is true.
- **What the page key guards.** `requests/page-guard.ts` holds the one list `GUARDED_REQUESTS` and the one wrapper used at registration for the soft requests `lease.take`, `lease.handBack`, `viewer.open`, `external.prepare`, `clipboard.send`, `clipboard.fetch`, `space.run`, `orphan.run`, `space.create`, `space.logs`, `project.output` and `credential.list` (delete and reset lose files and work, even while a person has control; `space.create` adds a computer, a remote one too, `space.logs` reads a computer's console lines and `project.output` reads what a project printed), and the strict requests `project.run`, `project.port`, `credential.save`, `credential.delete`, `credential.answer` and `credential.leftOver`. Soft refuses a missing or wrong key, and goes on without one where Orca cannot encrypt its store, because a person must always be able to take control; strict refuses everything but `ok`, and where the key state is `unavailable`, or reading the key back fails, answers `not_supported` with a sentence that says Orca cannot keep secrets, so the page shows it and repeats nothing. Before a refusal the worker reads the key back itself (`held`, 1 s, shorter than the page's 2 s): where that fails the page has no key either, so a soft request goes on; a lost key is written again. A read that is only slower than 1 s lets a soft request go on but answers a strict one `not_from_page`, so that the page reads the key again; once a call to the store has been unanswered for 2 s, as long as a page waits, it counts as failing. A refusal is `{ ok: false, error: { code: 'not_from_page', message: 'Press it again in Pasokon.' } }`, checked before any service call and before the rest of the input, so `project.run` and `project.port` with a missing, empty or wrong key answer `not_from_page`, not `invalid_input`. The page reads the secret once more and repeats the request once.
- **What it does not stop.** A program that may write to the plugin's folder can change a development plugin, its worker and checks included. One that makes the secret store fail opens the soft requests. One that speaks to Orca's runtime directly can open a panel session and read the key.

## Tests

`orca plugin test plugin` covers discovery, the child pipes with a real Node child script, back-off,
the fake HTTP daemon, mapping and health, `rev` and posting, workspaces, every request, the page key
and every guarded state and name, the remote token store and sends, the hook, attention, settings,
privacy and the real daemon when `PASOKON_BIN` is set. The page test compares
each real page's stylesheet links with its fixture page after resolving paths. The fixture still builds
and passes its page checks; the real plugin is never loaded into Orca by these tests.

## See next

- [ui-architecture](ui-architecture.md) for how the frames use the contract.
- [plugin-testing](plugin-testing.md) for the fixture and the traps in the test kit.
- [architecture](architecture.md) for the daemon and the two keys.
