---
summary: The external viewer: /x routes, page sessions, whose key is whose, closing order, pinned files and limits
paths: crates/pasokon/src/daemon/external/**, crates/pasokon/src/daemon/server/external/**, crates/pasokon/src/daemon/server/operator/external.rs, crates/pasokon/src/daemon/hub/person.rs, crates/pasokon/src/daemon/desktop/connections.rs, crates/pasokon/tests/external/**, crates/pasokon/tests/live_docker/external.rs, crates/pasokon/tests/live_docker/external_chrome.mjs, crates/pasokon/tests/live_docker/external_reconnect.rs, crates/pasokon/tests/live_docker/external_reconnect.mjs, plugin/src/worker/requests/external.ts
updated: a0cb750
---

# External viewer

A person presses "Open External Viewer" and their browser shows Cua's own viewer page for one Space
through the daemon's `/x` surface. It is view only unless the person holds the lease, and hand back
closes it before the lease moves. The internal Orca viewer is separate; see
[daemon-viewer-and-input](daemon-viewer-and-input.md) and [viewer-and-video](viewer-and-video.md).

## Addresses and routes

| Route | What it does |
|---|---|
| `POST /v1/operator/spaces/{id}/external` | Operator guard; body `{}`; `hub.viewer_admit` first; no call to the Space; answers `{"url":"http://127.0.0.1:<port>/x/<nonce>","expiresAt":<ms>}` |
| `GET /x/{nonce}` | Takes the nonce out first, always; checks expiry and lease epoch; fetches the page files; mints a Cua viewer ticket; installs a session; `303` to `/x/{sid}/viewer/#ticket=<key>&clipboard=0&audio=off` (with `&view_only=1` for a view-only page) |
| `GET /x/{sid}/viewer/` and `/x/{sid}/viewer/{file}` | Our `index.html` (also bare `/viewer/`) and `pasokon.js`, plus Cua's `index.css`, `viewer.js`, `audioWorklet.js` and `captureWorklet.js`; nothing else |
| `GET /x/{sid}/watch` | Answers at once: 204 (empty) while the session lives, 401 when there is none or it has closed. It never waits |
| `POST /x/{sid}/{service}/{method}` | Exactly six paths: `SystemService/GetCapabilities` and `StreamService/{ListTargets,OpenMedia,CloseMedia,SetPreferences,RequestKeyframe}`; anything else is 404 and never sent on |
| `GET /x/{sid}/media?ticket=<media ticket>` | WebSocket upgrade; query holds only `ticket`; the ticket must be one OpenMedia gave this session |

Each `/x` route gets its own guard middleware (`crates/pasokon/src/daemon/server/external/guard.rs:19`): exactly one `Host: 127.0.0.1:<port>`,
`Origin` absent or exactly `http://127.0.0.1:<port>` (required on POST and WebSocket), and `Sec-Fetch-Site` absent, `none` or `same-origin`. Operator
and agent tokens are never accepted there, and the page key never opens `/v1` (the existing guards are unchanged). `/x` logs only the refused status
(`log::refused`); no nonce, sid, key, ticket, Origin or Space error text is logged.

Page files carry their content type plus `Cache-Control: no-store`,
`Referrer-Policy: no-referrer`, `X-Content-Type-Options: nosniff`,
`Cross-Origin-Opener-Policy: same-origin`, the fixed `Permissions-Policy`, and CSP:

```text
default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' blob: data:; media-src 'self' blob:; worker-src 'self' blob:; connect-src 'self' ws://127.0.0.1:<port>; frame-ancestors 'none'; base-uri 'none'; form-action 'none'
```

Proxied calls keep only status, `content-type`, `grpc-status` and `grpc-message`, and add `nosniff`,
`no-referrer` and CSP `default-src 'none'; sandbox`. The closed page is fixed HTML, 401, with CSP
`default-src 'none'; style-src 'unsafe-inline'` and no script; a wrong page hash answers 502 with
its own fixed page.

The index is ours because reloading it is what stops Cua's script: it loads Cua's `index.css` and `viewer.js` plus `pasokon.js`, which asks `GET
/x/{sid}/watch` once a second. The picture hides with opacity, not visibility, because Chrome takes the focus away from a hidden field when a stream's
socket closes; it returns with the next 204 watch answer, and a watch answer asked for before the socket closed is ignored. When the session has ended
the watch answers 401, `pasokon.js` calls `location.replace(location.pathname)` and the daemon serves the fixed closed page (`This viewer is closed.
Open it again from Orca.`, with no picture and no fragment to keep the key in the address). If two asks in a row fail, as when the service has
stopped, it replaces the body with one paragraph holding that same sentence and takes the fragment out of the address; it does not navigate, because
the browser would show its own error page. The watch must never be a waiting request: a browser keeps six HTTP connections to the daemon for all
viewer tabs together, so six waiting watches would stop a seventh page and every call of the others. The route uses no call slot, touches no lease,
activity or Space, and logs no 204.

When the page's media socket drops while its session lives, Cua's page reconnects with the same media ticket for ordinary close codes (1006, 1005 and
others). Cua closed that media session's input when the socket went (`release_all` closes the native input session) and kept the closed one, so every
key and click is refused (`window_unavailable`, "interactive input session is closed") until a reload (live run 17, finding 1). `pasokon.js`'s
WebSocket class adds an `onclose` accessor pair: the setter wraps a function handler, calls it with `this` and `{ code }`, keeps 1000, 4400, 4401,
4404, 4410, 4429 and 4500 (Cua decides well on those) and turns every other code into 4401; a non-function handler goes to `super.onclose` as it is,
the getter returns `super.onclose`, and the constructor's `close` listener (count, hide, ask) still runs first. Cua closes a session's input with its
socket, so a page attaching to that session again can only watch; 4401 makes it call OpenMedia and open a new media session. Reloading the page was
rejected (it loses what the person set in the page and can loop), as was refusing a second socket in the proxy (the browser only sees 1006 and would
retry the same ticket until it expires). The daemon
closes the old media session when its socket ends, because one without a socket keeps encoding (16 of them cost about 430 MiB and half a core). Decided, no change: while the session lives and the page connects again, the old picture shows dimmed under
Cua's "Reconnecting…"; it is hidden only until the service says the session lives.

## Whose key is whose

- **Operator token**: only on the `POST .../external` route from the worker. Never in the URL.
- **Nonce**: a one-time 64-hex `Token` in the browser URL, good for 60 s, at most 32 in the daemon
  (the oldest goes); it remembers the Space and its lease epoch.
- **Page key (`sid` + `key`)**: `sid` names the session in `/x/{sid}/...`; `key` is in the URL
  fragment (`#ticket=<key>&clipboard=0&audio=off`, with `&view_only=1` for a view-only page) and
  sent by the page as `x-cua-env-authorization: Bearer <key>` on the six calls. The key is never
  sent to the Space. `clipboard=0` hides Cua's clipboard button, and `audio=off` starts Cua's page
  muted with a "Sound off" button a person can press.
- **Cua viewer ticket**: minted by the daemon on the Space (`CreateViewerTicket`, 12 h, clipboard
  off, no files, `audio_uplink` off; `AllowActivation` only when the owner is `Human`, else
  `ViewOnly`) and used only by the daemon upstream in `x-cua-env-authorization`. Control pages
  share the fixed identity `pasokon-person` so a person's next page is not refused during Cua's
  5 s input hold (which has no release on hand back); two open control pages can both type. The
  ticket only refuses sound going in (the microphone); the computer's desktop sound still reaches
  the page, which starts muted because of `audio=off`.
- **Media ticket**: comes out of OpenMedia's `ws_path`; the page puts it in
  `/x/{sid}/media?ticket=<media ticket>`. The proxy never forwards cookies, `Origin` or our key,
  only Host, `upgrade`, `connection` and `sec-websocket-*`; the answer 101 carries only the same
  kinds of headers.

## Starting, limits and closing

Opening a page (`crates/pasokon/src/daemon/server/external/enter.rs:23`) takes the nonce,
checks `viewer_admit`, `lease_now` epoch and owner, acquires the Space connection, fetches the
five files once per daemon (15 s total, 1 MiB each, sha256 checked; a wrong hash keeps nothing and
the next open retries), mints the Cua ticket, and installs the session under the registry lock.
Install refuses when the Space is barred, when `lease_now` differs from the step-1 snapshot, or
when the Space is no longer running; nothing is left installed.

Limits: sessions last 12 h; at most 8 page sessions (a ninth closes the oldest); at most 16 media sessions per page (the oldest is closed with
CloseMedia); at most 4 sockets per page session; call bodies 64 KiB, answers 1 MiB, 15 s; WebSocket handshake 10 s and a stalled write 30 s ends both
sockets. OpenMedia answers are read as a 5-byte gRPC-Web frame header and the first data frame decoded with prost
(`crates/pasokon/src/daemon/external/open_media.rs:19`); the media id and ticket are noted before the page gets the answer, and a cut during OpenMedia
sends CloseMedia and answers 401. CloseMedia, SetPreferences and RequestKeyframe are only allowed for a media id of this session. A paste into a
controlled page is typed into the computer, and Cua's page logs one harmless refused `PresenceService/Join`.

Closing order (`crates/pasokon/src/daemon/external/close.rs:32`): under the registry lock bar the
Space, take its nonces and sessions out and fire every cut token; wait up to 1 s for sockets and
calls to end; CloseMedia every media session together for at most 1 s and leave leftovers in the
background; if any page had control call `connections.require_reset(space)`. The registry keeps a
list of sessions already taken out whose closing has not finished
(`crates/pasokon/src/daemon/external/registry.rs:148`, `:175`); the ninth page pushes the oldest there
and a watcher puts a session there too. `close(space)` also waits at most the same 2 s (`IDLE_WAIT`
plus `CLOSE_WAIT`) for any of that Space's sessions something else is already closing, because a
second hand back or a page pushed out by the ninth would otherwise let control move first. Dropping
the returned `Bar` lifts the bar. `release_and_hand_back`
(`crates/pasokon/src/daemon/hub/person.rs:196`) checks `lease_now` with the same epoch and an owner
other than `Agent` first (a wrong epoch or an agent closes nothing), calls `close(space)` before
taking the person lock, holds the `Bar` until `hub.hand_back` answers, then lifts and hands back.
Declining an agent's request (`AgentRequestedHuman`) closes its view-only pages too, then hands back
without the person lock or a lift because nobody took control. A later failure leaves the pages
closed and the Space open for a new page. One watcher per session
(`crates/pasokon/src/daemon/external/watch.rs:26`) is the second line: it closes on Space stop,
delete, busy/hub close, a controlled page whose lease is no longer `Human` with its epoch, daemon
shutdown, or 12 h. Taking control does not close a view-only page.

## Pinned files (Cua v0.36.21)

| File | SHA-256 |
|---|---|
| `index.html` | `6373b22307c629bbb6811e3baaf046bcdcd0074fb87245a6ef79f5d3f0913228` |
| `index.css` | `e4753e6ac86c2142a1912b79823c5edb2149dde8a69272d899df2b7713da921b` |
| `viewer.js` | `229d32911abfe67e754a94f45ac78efa0c69d119f83b9b74f127f3287f78d855` |
| `audioWorklet.js` | `055d517c0328fdfe6899dfa502ca7e60fd750e02adca860f500a85d97769fe4f` |
| `captureWorklet.js` | `9cdafdbe7bb59622a9d0cdd63bfd4d9e87644c65210a9b7050e80aef2c4062b0` |

None of Cua's files is copied into this repo (they are FSL); our own `index.html` and `pasokon.js`
are in `crates/pasokon/src/daemon/server/external/page/`. Cua's five files are still fetched and
hash-checked, `index.html` too, so a changed Cua page still answers the 502 page. In-process tests
serve their own tiny files through the testing-only `start_with_viewer_hashes` seam, and a normal
server refuses them with the 502 page. When Cua is updated, update the expected hashes in
`crates/pasokon/src/daemon/external/page.rs` and the mirrors in
`crates/pasokon/tests/live_docker/external.rs`, then run the in-process external tests and the
ignored live external test (including its headless Chrome half). Until all hashes match, opening an
external page answers the fixed 502 page and keeps no files cached.

## See next

- [architecture](architecture.md) for the daemon's surfaces and the two keys.
- [daemon-server-and-tools](daemon-server-and-tools.md) for guards, bodies and safe errors.
- [daemon-viewer-and-input](daemon-viewer-and-input.md) for the separate in-Orca viewer and person input.
- [orca-worker](orca-worker.md) for `external.prepare`.
- [sidebar-and-tab](sidebar-and-tab.md) for the menu that asks for the link.
