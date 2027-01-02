---
summary: Remote computers: addresses, tokens, saved secrets, checks, refusals and the plugin, and the example server
paths: crates/pasokon/src/remote/**, crates/pasokon/src/daemon/hub/remote.rs, crates/pasokon/src/daemon/hub/remote_checks.rs, crates/pasokon/src/daemon/timers/remote.rs, crates/pasokon/src/daemon/server/operator/spaces.rs, crates/pasokon/src/daemon/server/operator/external.rs, crates/pasokon/src/daemon/process/environment.rs, crates/pasokon/src/daemon/desktop/viewer/media.rs, crates/pasokon-core/src/registry/record.rs, crates/pasokon-core/src/registry/state.rs, crates/pasokon/tests/remote/**, crates/pasokon-core/tests/registry/remote.rs, crates/pasokon/tests/live_docker/remote.rs, crates/pasokon/tests/live_docker/example_server.rs, crates/pasokon/tests/live_docker/example_server/**, crates/pasokon/tests/fixtures/example-server/**, examples/remote-docker-server/**, plugin/src/worker/remote/**, plugin/src/worker/requests/spaces.ts, plugin/orca-plugin.json
updated: d7235ed
---

# Remote computers

The service can hold, watch and drive a computer reached by address and token: a running `cua-spacesd` on another machine, next to its Docker computers. The Orca plugin can add one from its New computer form: the worker sends the address and token to the service, keeps the token in Orca's encrypted secrets and gives it back after each service start.
Core rules are in [control-and-limits](control-and-limits.md), the hub in [daemon-hub](daemon-hub.md), HTTP in [daemon-server-and-tools](daemon-server-and-tools.md), the viewer in [daemon-viewer-and-input](daemon-viewer-and-input.md), and the Cua client traps in [cua-gotchas](cua-gotchas.md).

## What it is

A remote Space is a saved `SpaceRecord` with `backend: remote` and `remote_address: <normalized base URL>` (`crates/pasokon-core/src/registry/record.rs`). `remote_address` is a `Private` string: it saves as a plain JSON string and prints `[private]` in `Debug`. `STATE_VERSION` stays 1 and old state files without the field load as before.
A remote record without an address, or another record with one, is unreadable like other bad state; `State::add` refuses a second record with the same address with `invalid_input` "This computer is already in pasokon." (`crates/pasokon-core/src/registry/state.rs`).

The hub keeps a `Remotes` table (a std mutex over a `BTreeMap<SpaceId, Entry>`) with each remote's endpoint, optional token, last trouble, consecutive misses and kept probe client (`crates/pasokon/src/remote/registry.rs`).
The lock is never held across an await. `Hub::open` builds it from loaded records; every entry starts with no token and `WaitingForToken`. The `Hub::open` signature did not change.

## Address and token rules

`crates/pasokon/src/remote/address.rs` accepts only a trimmed address of 1 to 2048 characters that starts with `https://` or `http://` in any letter case; otherwise `invalid_input` "Enter an address that starts with https://."
It refuses user names or passwords, `?`, `#`, control characters and spaces (checked on the raw text because `Endpoint::parse` drops queries and fragments silently) with "The address is not valid." Plain `http://` works only when the host is exactly `127.0.0.1`, `[::1]` or `localhost`; anything else is "Use an https address. Plain http only works for this Mac."
`EndpointKind::Relay` addresses are refused with "Cua relay addresses do not work here." A path prefix is kept. The saved text is the endpoint's normalized base URL (`Endpoint::base_url().as_str()`). That saved text, after percent-encoding, may not pass 2048 characters either; the error is "The address is not valid."

`crates/pasokon/src/remote/token.rs` holds a `RemoteToken` around a `Private`. It trims and accepts 1 to 4096 visible ASCII characters (0x21 to 0x7e), else `invalid_input` "The token is not valid."
It has no `Serialize` and its `Debug` shows only `RemoteToken`.

`crates/pasokon/src/remote/trouble.rs` defines `WaitingForToken`, `TokenMissing`, `TokenRefused`, `NotAnswering` and `NoDesktop` with fixed sentences only. Cua's `Unauthenticated` and `PermissionDenied` map to `TokenRefused`; `FeatureUnsupported` and `DesktopNotReady` to `NoDesktop`; everything else to `NotAnswering`.
To `CoreError`, `TokenRefused` is `invalid_input` and the rest `backend_failed`. Cua's own error text, the address and the token never enter a message or log.

## Where the address and token live

`state.json` holds the address as plain text in `remote_address`; it never holds the token. In the service the
token lives only in memory in the `Remotes` entry, so reopening the hub shows "Waiting for its token." until a
token is set again. The Orca plugin keeps it in Orca's encrypted secrets, under the one key `remoteTokens` as a
JSON object of Space id to token (`plugin/src/worker/remote/store.ts`), and gives it to the service after each
service run (`plugin/src/worker/remote/tokens.ts`). A token is never in `daemon.json`, a snapshot, an agent
answer, an error or a log line. The snapshot has no address field.

## Creating, connecting and power

`Hub::create_remote(name, binding, url, token)` checks the hub is open, parses the address and token, validates a
trial record on a clone of the state (bad name, bound workspace or repeated address fail before any network
call), runs `check_new` (connect with `connect_timeout` 5 s and `probe_timeout` 8 s, read capabilities, map `os`
to `Guest` with unknown as `NoDesktop`, then `wait_desktop_ready(20 s)`), all within 40 s. Only then does it
generate the id and, under one lock, check open again, add and commit the record, put the entry in `Remotes`,
put a `SpaceRuntime` (`remote-<id>`, `id.container_name()`, `Running`, memory 0) in `inner.runtime`, and bump.
Nothing is saved on any failure. It never uses the start gate or Docker, so it works while Docker is off.

`Hub::set_remote_token(id, Option<token>)` refuses unknown ids with `space_not_found` and non-remote records
with `invalid_input` "This is not a remote computer." `None` sets `TokenMissing`, removes the runtime and
cancels its running calls; a token is stored and one check starts in the background while the call answers at
once. Both paths touch the operation version (dropping cached desktop connections) and bump.

`Hub::connect` for a remote record uses `remote::connect` inside the same 10 s limit. `Hub::start` answers a
running remote as today; otherwise it runs one Start operation that checks again with the saved token, without
the start gate. Success makes it Running; failure is that trouble's error. Start while waiting for its token
keeps saying so, and taking control does not wait for a Start.

Pause, stop, restart and reset for a remote are `invalid_input` "A remote computer cannot be paused, stopped,
restarted or reset from here.", checked under the same lock as the not-found check, before any operation is
made and before `paused_by_person` changes. Logs are `invalid_input` "A remote computer has no logs here." The
external viewer link is `invalid_input` "The browser view only works for computers on this Mac.", refused
before a nonce is made. Idle pauses skip remote records. Delete cancels calls and closes viewers as today,
never calls the backend, removes the record and then the `Remotes` entry, and sends nothing new, except that a
running agent command is ended on that computer.

In a snapshot remote records do not count in `running`, their memory is 0, a busy operation still comes first,
and without a runtime the status is `Failed` with the trouble's text (not "Docker could not be checked yet." or
"This desktop is missing."). Docker's refresh preserves every remote record's `inner.runtime` entry on success
and leaves it alone on failure.

## The plugin part

`plugin/orca-plugin.json` adds `secrets:own` to its four older capabilities so the worker can use Orca's secrets. `space.create` with `source:`
`{ kind: 'remote', url, token }` needs the [page key](orca-worker.md#who-may-act-as-the-person): without it the request
is refused before the address is looked at and no token is kept. It then trims both, refuses either empty, needs a ready service and local workspace, and checks
`secrets.protection` is `os-keyring`; else it answers "Orca cannot keep the token safe on this Mac, so nothing was added." It
POSTs `/v1/operator/spaces` with `{ name, workspace, remote: { url, token } }` within 45 s (the service 40 s); the page must
wait 60 s, set in the pages' bridge (Orca's default is 30 s; see [sidebar-and-tab](sidebar-and-tab.md#remote-computers)). It passes the service's refusal through, saves the token
in `remoteTokens` and answers `{ spaceId }`. If the save fails it POSTs `/spaces/{id}/run` `{ op: 'delete' }` in 2 s and
answers "Orca could not save the token, so the computer was not added. Try again."; if that delete is refused too, it
answers "Orca could not save the token. If the computer is in the list, remove it, then try again." Docker creation and
its body are unchanged. After each service start the worker sends every remote Space's saved token once (or null when
none is saved, not during a create); failed answers retry at the next snapshot. A created id counts as sent and fresh, so
cleanup does not drop it until a snapshot shows it; a new service run forgets fresh ids, so a computer deleted before any
snapshot showed it loses its token then. Cleanup removes remote ids no longer in the snapshot, starts only when the
wanted ids changed (and again after each service run or create), and deletes the secret when empty; it is skipped during a
create, and `stateSetAside` protects the tokens only in the run that set the file aside. A token is never in an answer, a
log line, a post, a snapshot or an error. In mapped Spaces `can.clipboard` is true while teleport, external viewer, reset and suspend are false; see [orca-worker](orca-worker.md).

## Checks

A timer step in `crates/pasokon/src/daemon/timers/remote.rs` runs every 15 s, one round at a time, separate from
Docker's refresh. For each remote record with a token and no operation it calls `refresh_capabilities` on the
kept probe client (connecting first when there is none; a check without a kept connection has 13 s, 8 s for
native gRPC plus 5 s, others 5 s), all at the same time. A
`TokenRefused` (or `NoDesktop`) acts at once; `NotAnswering` acts on the second miss in a row. Acting removes
the runtime, sets the trouble, touches the operation version, cancels running calls with `space_not_running`,
and bumps. Success resets the misses and, if it was not running, makes it Running, touches the operation
version and bumps. A result is dropped when the record, its token or its operation version changed during the
check. A slow remote therefore never delays Docker's refresh or another remote's check.

## Server, media and proxy safety

`POST /v1/operator/spaces` takes an optional `remote: { url, token }` (unknown fields denied; left out means
Docker as today). With it the route calls `create_remote` and answers the same `{ spaceId }` after the check.
`PUT /v1/operator/spaces/{id}/token` takes `{ "token": string | null }` (the field must be there, no other
fields) and answers `{}`; it is operator-only. No body holding a token derives `Debug`. Agent routes never show
an address or token, and agents cannot add a computer or set a token.

The viewer media socket uses `cua_spacesd_client::connect_websocket` with the same configuration and the
request's `limit` as its time limit, so `wss` and proxies work as in Cua's calls and Docker viewers behave as
before. WebSockets trust only the bundled certificate roots; with a private certificate the viewer falls back
to still pictures.

Cua sends even loopback calls through `HTTP_PROXY`, which would hand a token to a proxy in plain text. When the
service re-executes itself it sets `NO_PROXY` to the existing `NO_PROXY` (or else `no_proxy`) plus
`127.0.0.1,localhost,::1`, without repeats; an existing `*` stays as it is
(`crates/pasokon/src/daemon/process/environment.rs`).

## Example server

`examples/remote-docker-server/` has Compose (desktop and Caddy on ports 80 and 443), Caddy routes,
`.env.example`, `firewall.sh` and a short README; the live test is
`crates/pasokon/tests/live_docker/example_server.rs`, with its override and test Caddyfile in
`crates/pasokon/tests/fixtures/example-server/`. It has three networks: `web` for Caddy's public ports, `edge`
(internal, bridge `pasokon-edge`) between Caddy and the desktop so only Caddy reaches port 3211, and `desktop`
(bridge `pasokon-desk`) for the desktop's outbound traffic. An internal network still has an address on the VM, so
`firewall.sh` closes the VM to both bridges. It runs before Docker, which starts the desktop while it starts itself. Caddy's log filter deletes `request>headers`
and `request>uri` because Caddy hides `Authorization` itself but not `x-cua-env-authorization`, and media
tickets are in the address; there is no access log. Not tested: a real public certificate and live video over
it, Tailscale Serve or Cloudflare Tunnel, and `firewall.sh` on a real VM (it was tested only in a throwaway
container). The test compares the desktop image in `compose.yaml` with `DESKTOP_IMAGE`, so a new desktop image
means changing both.

## What does not work, and why

- Pause, stop, restart, reset, logs and the browser external view are refused for remote records: those
  operations and routes belong to this Mac's Docker desktop or to Cua's own viewer page.
- Relay addresses are refused, and plain `http://` only works for loopback addresses, so a token is never sent
  unencrypted over a network.
- The service itself does not save the token, so a reopened daemon waits until the plugin or another operator
  sets it again; there is no route or UI to edit an address.
