---
summary: The Orca plugin worker: daemon child, state, workspaces, requests, hook, attention and the decisions behind them
paths: plugin/orca-plugin.json, plugin/src/worker/**, plugin/src/ui/panel/index.html, plugin/src/ui/tab/index.html
updated: b245a44
---

# Orca worker

The real plugin lives at `plugin/`: `plugin/orca-plugin.json` and `plugin/src/worker/`. It starts the
`pasokon daemon` as a child, holds its operator token in memory, maps the daemon's snapshot to the
contract, and answers the UI's requests. The four real pages are `plugin/src/ui/panel/index.html` and
`plugin/src/ui/tab/index.html` with their `main.ts`. The UI contract stays in
`plugin/src/protocol.ts`.

## Parts

| File | Job |
|---|---|
| `src/worker/main.ts` | builds the parts, wires events, timers and recheck |
| `src/worker/deps.ts` | the real clock, timers, spawn, loopback HTTP, files and `pbcopy` |
| `src/worker/sidecar/{find,process,supervisor}.ts` | find the binary; one run and its pipes; discovery, back-off, connection |
| `src/worker/daemon/{client,errors,watch}.ts` | operator requests; error table; the 25 s long poll |
| `src/worker/state/{map,health,publisher}.ts` | wire to contract (pure); checks and `health.state` (pure); `rev` and posting |
| `src/worker/workspaces/{list,sync}.ts` | local workspaces, focus, sync and removal |
| `src/worker/requests/register.ts` and `{spaces,lease,setup,tab,later}.ts` | every contract request in one Record |
| `src/worker/{launch-hook,attention,settings}.ts` | agent env, notifications and status bar, the idle setting |

`src/worker/testing/` has the fake daemon (a real loopback HTTP server), the fake child script used by
process tests, and the rig that mounts the worker over them. Tests sit beside the code.

## What the code does not show

- **Why a status bar item.** Orca stops an idle plugin worker when nothing is waiting for it. With a
  status bar item in the manifest, Orca keeps the worker running while the plugin is enabled, and the
  worker holds the daemon that agents are using. Without it the daemon would stop under them. The
  item is also the place the person sees that an agent needs them.
- **The empty-list rule.** `POST /workspaces/sync` carries `complete` only when Orca's `workspace.list`
  answer is not truncated **and has at least one row in the whole answer**. Orca may answer while it
  is still loading; a wrong `complete: true` makes the daemon mark every Space's workspace as removed.
  A failed list sends nothing, and the last good list is sent again whenever the daemon becomes ready.
  An older list answer is dropped and syncs go one at a time, because a complete sync without a
  workspace takes its computer's binding away for good.
- **No signal on stop.** On deactivate the worker closes the daemon's stdin and waits up to 35 s. It
  never calls `kill`: a second signal during shutdown exits the daemon at once, and that can drop a
  desktop that is being created or lose saved state. The stdin EOF is the daemon's own ordered close.
  Orca may stop waiting after 2 s, but the close request has already been delivered.
- **`workspace.open` first.** `editor.open` on a workspace that is not showing answers `{opened:
  true}` and loads nothing. `tab.open` therefore writes the `.pasokon` file, opens the workspace, and
  only then asks the editor to open the relative path `.pasokon/<id>.pasokon`.
- **The daemon child.** The first stdout line must arrive within 60 s and be at most 64 KiB; stderr is
  always drained (or a full pipe blocks the daemon) with at most 20 lines per 10 s reaching `orca.log`.
  A wrong protocol or version stops the child and is not restarted by itself; `setup.recheck` tries
  once more. A missing binary is looked for every 30 s. Lost runs retry after 1, 2, 5, 10, 30, 30 s;
  being ready for 60 s resets that to 1 s. Each start has a new run number, so late lines, polls and
  answers of an old run are dropped. A start that never gets a first line (exit, timeout, broken
  line, bad port or token, or a spawn that throws) becomes `failed` with
  "The pasokon service did not start." instead of staying `checking`.
- **One token, never written down.** The operator token is only in the `Authorization` header during a
  request and in the ready line read from stdout. It is never logged, posted, stored or placed in a
  failure message.
- **`rev` and joining posts.** `rev` starts at the worker's clock so a restarted worker is still ahead
  of what a UI frame holds, and rises by one only when a Snapshot is posted. A full change coalesces
  to one post per 500 ms with the newest state kept; a lease change posts at once; a change to only
  `lastActiveAt` or `lastActionAt` posts at most once per 30 s. `state.get` flushes a pending post
  first, and `viewer.heartbeat` answers the last posted rev with `viewer: 'gone'`.
- **Health is careful with input.** `checking` is only before the first result and while rechecking
  after `blocked`; a routine recheck never leaves `ok`. Docker failing on the first snapshot blocks at
  once; once `ok`, a Docker failure blocks only after 12 s. A failed PATH check shows but never blocks.
  The sidecar check can be `missing` (with the install command), `wrong`, or the daemon's own message.
- **Rechecking.** `setup.recheck` asks for a fresh sidecar attempt, a workspace list, a PATH check and
  a forced snapshot. Its request answers at once; `health.state` stays `checking` until those parts
  return.
- **`.pasokon` files.** `tab.open` checks `.pasokon` and both files with `lstat` before writing
  anything: a symlink, directory or other file answers `backend_failed` and leaves the workspace
  untouched. Equal content is not rewritten.
- **Requests never wait.** While the daemon is not ready, daemon requests answer `not_ready` at once
  instead of queueing. Every handler goes through one wrapper that turns any throw into
  `backend_failed` and logs only the request's name. The token field of a remote create is refused
  before it is kept anywhere.
- **Agents and people.** `agent.launch.before` reads only cached workspaces and spaces: a local
  workspace with a bound Space gets `PASOKON_SPACE_ID` and a cleaned `PASOKON_AGENT_LABEL` (at most 80
  characters, no control characters), and the command is never changed. One `notifications.show` per
  Space request epoch uses the Space's name only, never the reason, and the status bar changes to
  "Pasokon: needs you" until no Space waits.
- **Two workspace id shapes.** `workspace.list` and `workspace.changed` name a Git worktree
  `identity:<key>` when Orca knows its identity, while `agent.launch.before` gives the raw
  `<projectId>::<absolute path>` id; folder workspaces use the same `folder:<id>` in both. The hook
  matches an equal id first, then one unique local row with the same `projectId` and exact path on
  either side of the first `::`, so an agent launched in a Git worktree gets `PASOKON_SPACE_ID` too.
  The hook also compares `projectId`, but the daemon compares only the path after the first `::`
  when syncing workspaces, moving a raw-bound Space to the one `identity:` entry with that exact
  path if no Space holds that id yet instead of losing its binding.

## Tests

`orca plugin test plugin` covers discovery, the child pipes with a real Node child script, back-off,
the fake HTTP daemon, mapping and health, `rev` and posting, workspaces, every request, the hook,
attention, settings, privacy and the real daemon when `PASOKON_BIN` is set. The page test compares
each real page's stylesheet links with its fixture page after resolving paths. The fixture still builds
and passes its page checks; the real plugin is never loaded into Orca by these tests.

## See next

- [ui-architecture](ui-architecture.md) for how the frames use the contract.
- [plugin-testing](plugin-testing.md) for the fixture and the traps in the test kit.
- [architecture](architecture.md) for the daemon and the two keys.
