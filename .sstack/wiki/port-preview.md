---
summary: One Mac port for a Docker computer: core rules, route, snapshot, Cua backend, hub lifecycle, logs, limits and tests
paths: crates/pasokon-core/src/project/port.rs, crates/pasokon-core/tests/project/port.rs, crates/pasokon/src/daemon/host_ports.rs, crates/pasokon/src/daemon/hub/port.rs, crates/pasokon/src/daemon/hub/port_support.rs, crates/pasokon/src/backend/cua/network.rs, crates/pasokon/src/backend/cua/power.rs, crates/pasokon/src/backend/fake/**, crates/pasokon/src/daemon/server/operator/port.rs, crates/pasokon/src/daemon/server/wire/port.rs, crates/pasokon/src/daemon/server/wire/snapshot.rs, crates/pasokon/tests/daemon/port.rs, crates/pasokon/tests/daemon/port_ends.rs, crates/pasokon/tests/server/port.rs, crates/pasokon/tests/live_docker/port.rs
updated: d7235ed
---

# One Mac port for a computer

A person can let one Docker computer reach one port of this Mac's localhost, for example a dev server,
so the browser inside can open it. Everything else on the Mac stays blocked. An agent can never do
this: there is no agent tool, CLI command or MCP tool for it, and the catalog has no port tool. A
Space has at most one port (`hostPort` in the snapshot). Agents see the open port as `project_status`'s `hostPort` and
have no way to open one (see [agent-tools](agent-tools.md)). It is not saved to disk, and it is off after
a stop, a delete, a reset, a restart and after every start of the service; a pause keeps it.

## Core rules

`crates/pasokon-core/src/project/port.rs` holds `MIN_PORT = 1024`, `MAX_PORT = 49151` and `RESERVED =
[2375, 2376, 3211, 6768]`. `check_port` answers `invalid_input` "The port must be from 1024 to 49151."
outside that range and `PortBlocked` (`port_blocked`, wire name `port_blocked`, HTTP 409) "This port is
reserved and can't be opened." for the reserved four. `ErrorCode::PortBlocked` is in
`crates/pasokon-core/src/shared/error.rs`, mapped in `crates/pasokon/src/daemon/log.rs` and
`crates/pasokon/src/daemon/server/error.rs` alongside every other error code.

`blocked_program(path)` works on the full path with ASCII case ignored and is true when a path
component is `orca.app`, `docker.app` or `orbstack.app`; when the last component is `orca`, `pasokon`,
`sshd`, `launchd`, `dockerd`, `containerd`, `vpnkit`, `colima`, `limactl` or exactly `docker`; or when
the last component starts with `sshd-`, `com.docker.`, `orca helper` or `docker-`. An empty path is
true. This stops mistakes; it does not stop a program that lies about its name.

## Who listens on this Mac

`crates/pasokon/src/daemon/host_ports.rs` (`HostPorts { lsof, ps, limit }`) runs `/usr/sbin/lsof -nP
-iTCP:<port> -sTCP:LISTEN -Fp` and `/bin/ps -o pid=,comm= -p <pids>` by absolute path, with a cleared
environment, null stdin and stderr, `kill_on_drop`, a 64 KB output cap and one 3 s limit for the whole
check. Exit 0 or exit 1 with empty output is good; any other exit, missing tool, limit, or unreadable
line is `backend_failed` "The port could not be checked." It reads distinct `p<pid>` lines (ignoring
lsof's `f<fd>` lines). With no pid it connects to `127.0.0.1` and `[::1]` for 300 ms each at the same
time: a connection is `port_blocked` "A system service uses this port, so it can't be opened.", and
neither is ok because the person may start their server later. With pids it checks every path with
`blocked_program` and a blocked one is `port_blocked` "Orca, Docker or another protected program uses
this port, so it can't be opened."; a missing pid row is `backend_failed`; a pid, path or program name
is never logged or returned. The service never skips a close because the saved setting already looks
closed.

## Backend

`SpaceBackend::set_host_port(id, Option<u16>)` (in `crates/pasokon/src/backend/space_backend.rs`) opens
with `Some` and needs a running Space (`space_not_running`); `None` works in any power state; an
unknown Space is `space_not_found`. `crates/pasokon/src/backend/cua/network.rs` checks ownership with
the existing `locate` before touching anything. `Some(port)` calls
`cua.spaces().set_network(id.container_name(), NetworkSettings { preset: "localhost".into(),
localhost_ports: vec![port], ..Default::default() }, false, false)` and requires `applied == "now"`,
`network.enforcement == "enforced"`, `network.note == None`, preset `localhost`, exactly that one port
and no `all_localhost_ports`; anything else sets it back to closed and answers `backend_failed` "The
port could not be opened." `None` uses `NetworkSettings::default()`; any error, and for a container that
is up any `applied` but `"now"` (Cua then only saves the setting), is `backend_failed` "The port could
not be closed." `power::start`, when `locate` says Stopped, closes the saved setting
before the first Cua start and fails with that error if it cannot; a paused Space is not closed, so its
rules stay and come back on resume. `crates/pasokon/src/backend/fake/` records `Op::SetHostPort`, the
port of each call, `host_port(id)`, holds and `hold_set_host_port`, obeys the power rules and keeps the
setting over a stop so a missing close shows in tests.

## Hub

`Inner` keeps `ports: BTreeMap<SpaceId, PortEntry { port, closing }>` and `ports_checked:
BTreeSet<SpaceId>`, not saved to disk. `Hub` has one async lock per Space (`port_turn(id)`) and a
`HostPorts` with the real tools, replaceable in tests with `set_host_ports` under `feature =
"testing"` (`crates/pasokon/src/daemon/hub/state.rs`, `port_support.rs`, `port.rs`). The rule is that an
entry goes in before the backend is asked to open and leaves only after a close succeeded, so the
snapshot never hides a port that may be open.

`Hub::open_port` checks the port and that the Space exists and is local (remote is `invalid_input`
"This works only for computers on this Mac."), takes the port turn and checks the hub is not closing,
the Space is not busy (`space_busy`) and is Running (`space_not_running`), runs `HostPorts::check`,
then puts the entry in before asking the backend (15 s limit), bumping the change number when
`hostPort` changes. Same port already open and not closing is ok without a backend call; a switch
replaces the entry and lets Cua replace the setting in one call. After the call it looks again: no
operation began, still Running, not closing; on a failed backend call or that check it closes the port
and answers the first error. It runs in the route's `spawn_work`, ignores who holds control, and does
not count as agent activity.

`Hub::close_port` takes the turn and returns ok without a backend call when there is no entry and the
id is in `ports_checked`. Otherwise it marks an entry closing, calls the backend `None` (15 s limit),
removes the entry and adds the id on success (backend `space_not_found` counts as closed); on failure
it returns the error and keeps an entry shown, leaving `closing` set. `open_port` and a successful `create` add the id to `ports_checked`; opening on
an unchecked Space simply replaces the setting.

`execute_stop`, `execute_restart` (before the backend stop), `execute_reset` and `execute_delete`
(before the backend delete) close the port and go on even when closing fails, because a stopped or
deleted container reaches nothing and `power::start` closes again; after a successful stop or delete
the entry is dropped (`crates/pasokon/src/daemon/hub/power.rs`, `start.rs`, `delete.rs`). If a stop or
restart drops an entry whose close failed, the id leaves `ports_checked`, so the port is closed again
when the container runs, whoever starts it. Pause keeps the port. A container that a list shows as
stopped or gone without the hub gets its entry marked closing, and the worker below closes it.

After each successful list, `refresh` spawns one background worker, without holding the hub lock and
without delaying the refresh or the ready line, that closes the saved setting (`None`, under the
Space's turn) for every own container that is Running or Paused, orphans with a readable Space id
included, and not in `ports_checked`; success adds the id, failure leaves it for the next refresh.
Entries left closing are tried again after each refresh. After every refresh, open entries are
rechecked with `HostPorts::check`: a `PortBlocked` closes the port and logs the event, while a check
that could only not run changes nothing (`reconcile.rs`, `port.rs`). `Hub::close`, after setting
`closing`, closes every entry at the same time within one 3 s limit before today's wait, each under its
port turn, so an open that is under way ends first and then closes itself (`crates/pasokon/src/daemon/hub/close.rs`). If the service is killed instead, the port stays until the
next service start closes it.

## Route, snapshot and errors

`PUT /v1/operator/spaces/{id}/port` takes `{"port": 5173}` or `{"port": null}` and answers `{}`. Unknown
fields, a missing `port`, a string, a fraction, a boolean, a negative number or one over 65535 is 400
`invalid_input` "The request is not valid."; a port outside 1024 to 49151 is 400 `invalid_input` "The
port must be from 1024 to 49151."; a reserved port, protected program or system service is 409
`port_blocked`; unknown Space is 404 `space_not_found`; remote Space is 400 `invalid_input` "This works
only for computers on this Mac."; stopped or paused is 409 `space_not_running`; busy is 409
`space_busy`; a closing daemon is 409 `daemon_not_running`. It is operator-only: the agent token gets
401 `unauthorized` like its neighbours. The snapshot adds `"hostPort": number | null` to each Space
and bumps the change number when it changes; a closing entry is still shown
(`crates/pasokon/src/daemon/server/operator/port.rs`, `router.rs`, `wire/port.rs`,
`wire/snapshot.rs`, `crates/pasokon/src/daemon/hub/view.rs`, `types.rs`). Logs add only `port_opened`,
`port_closed` and `port_close_failed` with the Space id, never the port, a pid or a path (a testing
capture test checks this).

## Not covered and tests

While the port is open, agents in that computer can use whatever answers on it, over TCP and UDP; the
program check looks at TCP listeners only and works by name. The live test (`crates/pasokon/tests/live_docker/port.rs`, ignored like the others,
two computers A and B and two HTTP listeners on 127.0.0.1 in 20000..40000, `CUA_HOME` in a temp
folder) checks: before opening, A reaches neither by either name; opening P1 for A works by
`host.docker.internal` and `localhost`, P2 stays blocked, B reaches nothing and internet still works in
A; held connections by both names carry no more data after closing and new connections fail; open,
pause and resume works again; open, stop and start is closed; and a new hub on the same folder after a
dropped service closes it shortly after its first list. The in-process tests are in
`crates/pasokon/tests/daemon/port.rs`, `crates/pasokon/tests/daemon/port_ends.rs` and `crates/pasokon/tests/server/port.rs`.
