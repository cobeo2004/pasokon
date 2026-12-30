# pasokon B0 findings

The spike's code was removed in slice B2; it is in Git history at 917d044.

Tested 30 Dec 2026 on macOS Apple Silicon, Docker Desktop 29.10.2, Cua SDK 0.36.21, image
`ghcr.io/trycua/linux:24.04@sha256:ba25cc7555f4d8e84f4df46244ff50ed376c83de27bed8eeec04a586af7ade26`.
All Cua runs used a private `CUA_HOME` under `$TMPDIR` and `DO_NOT_TRACK=1 CUA_TELEMETRY=0`.
Facts 2-10 were run with `CUA_SECURE_DEFAULT=0` (legacy open network); the final live runs of
facts 7 and 10b used a new private `CUA_HOME` under `$TMPDIR` (home label `7ae7fbd4123f`) with
`CUA_SECURE_DEFAULT` unset (Cua's default firewall).

| Fact | Result | One line |
|---|---|---|
| 1 Build | yes | clean release build OK without protoc: exit 0, user 2207.48s + sys 95.43s, binary 85,076,960 B, 435 unique crates (1,596 tree lines); wall time invalid due Mac sleep |
| 2 Start | yes | digest image accepted; 3.57s / 3.31s create-to-ready; 2 GiB, runc, 127.0.0.1 ports only |
| 3 Ownership | yes, with caveat | `ai.cua.home` matches SHA-256 prefix; SpaceCreateOptions label is not on the container; ~/.cua unchanged |
| 4 Power | partly | suspend keeps file+window+memory; Cua `stop` also suspends; real Docker stop keeps file and closes window (0B / 0B is printed for any stopped container, so it does not measure memory freed) |
| 5 Tools | yes, one error | 26 Cua-mapped tools ran; driver `set_window_frame` reported `suspected_noop`; 4 daemon-only tools not tested |
| 6 Video / JPEG | yes | 0 frames over 184320 B even at 60fps full-motion worst case (960/12: 11.73fps, max 178087B; 1600/15: 14.53fps, max 101905B; all keyframes, ~12Mbps vs 1500/3000 requested); keyframe request 12-15ms from send (8ms after RPC return); still screen idle IDR 3s; JPEG ~135-142/s |
| 7 Held keys | no (keys stay down) | drop connection does not release Shift or left button at 1s/10s; new-connection up releases both; media-socket close auto-released both through ComputerService; all reads/moves/actions checked, new motion events required |
| 8 Viewer page | partly | holds: view-only input refused, input on open socket stopped by cut, ticket still worked directly on Space port; not proven, first checks of B4: ticket revocation, and viewer page in a real browser under prefix (no browser ran the page; absolute-path scan only sees single/double quotes) |
| 9 Telemetry | yes (no telemetry host) | 406 lsof samples ~10/s (a failed lsof still counted as a sample); only ghcr.io 20.205.243.164 and pkg-containers.githubusercontent.com 185.199.110.154 / .111.154 seen; no PostHog |
| 10 Network helper / firewall | yes | legacy `CUA_SECURE_DEFAULT=0`: no helper, host.docker.internal and another Space IP:3211 reachable; firewall on (default): helper cua-vmm/helper:2 privileged (host PID, /:/host, 256MiB) returns and outlives Spaces — its `ai.cua.home` label only names the creating home, it is shared by every Cua home and remove_helper_if_unused() removes it only when no other `ai.cua.managed` container exists; host.docker.internal and B:3211 blocked, example.com and Mac SDK on 127.0.0.1 work, localhost preset opens one port (applied=now, no new Space), cleanup leaves no labelled container/network and helper image (33,875 B) in place |

## 1. Build

Command: `rm -rf target` then from an empty `target/`, with `protoc` absent from PATH
(`command -v protoc` -> none) and `PROTOC` unset:
`/usr/bin/time -p env -u PROTOC ~/.cargo/bin/cargo build --release -p b0-spike --locked`.
```
protoc=none PROTOC=unset
    Finished `release` profile [optimized] target(s) in 7m 47s
real 9145.52
user 2207.48
sys 95.43
BUILD_EXIT=0
```
- Exit code 0; no `protoc` needed (`cua-proto` compiled its protos in-process). The requested
  feature set `cua-sdk = { version = "=0.36.21", default-features = false, features = ["local",
  "spaces", "media"] }` built cleanly; no feature set was run that failed.
- **Wall time is not valid**: the build started 18:32 and the Mac slept during it, finishing at
  21:04; `/usr/bin/time -p real 9145.52` is 2h32m of wall clock. Cargo's own "7m 47s" is the
  active compile time it measured; the reliable CPU figures are `user 2207.48s` + `sys 95.43s`.
- Release binary size: 85,076,960 bytes (81.1 MiB) for that clean build. (The follow-up `fact6c`
  subcommand was added afterwards; its incremental release rebuild produced 85,177,968 bytes.)
- `cargo tree -p b0-spike --locked --prefix none`: 1,596 lines, **435 unique crate name+version
  entries (402 unique crate names)**; workspace tree is 1,602 lines.

Changes needed in backend-plan.md: no change to the protoc claim (confirmed); note the release
b0-spike binary is ~81 MiB and the tree has 435 unique crates, so it stays outside the 50 MiB
plugin bundle as section 2 already says.

## 2. Start

Command: `env CUA_HOME=$CUA_HOME DO_NOT_TRACK=1 CUA_TELEMETRY=0 CUA_SECURE_DEFAULT=0 ./target/debug/b0-spike fact2`
(run twice for first and second run).

Trimmed output, run 1:
```
fact2: digest accepted=yes
fact2: create returned after 3.57s
fact2: wait_desktop_ready ready=true reported=true in 2.39ms; create-to-desktop-ready=3.57s (first run)
fact2: spacesd endpoint=http://127.0.0.1:61496/ route=Ok("local 127.0.0.1:61496")
fact2: token from SDK matches spaces-credentials.json=true ; credentials entry has url=false
fact2: web_socket_headers=[]
fact2: CUA_SECURE_DEFAULT=0 containers with our home label=["pasokon-b0-2"] helper_present=false
fact2: HostConfig.Memory=2147483648 (expect 2147483648)
fact2: HostConfig.Runtime="runc" (expect runc)
fact2: HostConfig.NanoCpus=2000000000
fact2: container Config.Image=ghcr.io/trycua/linux@sha256:ba25cc7555f4d8e84f4df46244ff50ed376c83de27bed8eeec04a586af7ade26
fact2: published ports=["127.0.0.1:->3211/tcp"]   (HostIp=127.0.0.1, HostPort auto; Docker CLI omits the port in this format string)
fact2: every published port bound to 127.0.0.1=true
fact2: docker stats memory now=184.6MiB / 2GiB
fact2: second run stop=45.56ms start_rpc=88.69ms wait_desktop_ready=937.54µs start-to-desktop-ready=100.15ms
```
Run 2: create-to-desktop-ready 3.31s (create 3.29s + wait 16.65ms); stop 41.5ms + start 93.4ms +
wait 0.83ms = 104.6ms. The digest was accepted; no tag fallback was needed.
`SpaceCreateOptions` name -> container name `pasokon-b0-2`; image digest in `spaces.json` equals the pin.

How our process gets URL and token for `cua-spacesd-client`: in embedded mode `Space::spacesd()`
gives the endpoint (`http://127.0.0.1:<api_port>/`) and `spacesd.inner().token()` gives the token.
`$CUA_HOME/spaces-credentials.json` (mode 0600) holds `{"<space id>": {"token": ...}}` for a local
Space — it has **no `url` field**; the port is in `$CUA_HOME/sandboxes/<name>.json` (`host`, `api_port`),
and also from `spacesd.route()` (`local 127.0.0.1:<port>`). The file token matched the SDK token.

Changes needed in backend-plan.md: section 5/2 should say the local `spaces-credentials.json`
holds only the token (no `url`); the URL comes from the SDK endpoint or
`$CUA_HOME/sandboxes/<name>.json` (`host`, `api_port`). Digest pinning works and counts on hosts
are all 127.0.0.1; create-to-desktop-ready was 3.3-3.6s and stop/start ~0.1s on this Mac.

## 3. Ownership

Command: `env ... ./target/debug/b0-spike fact3`
```
fact3: ~/.cua before create: present=true entries=296
fact3: space id=local:pasokon-b0-3 name=pasokon-b0-3 sdk labels={"pasokon.b0.label": "from-space-create-options"}
fact3: container label names (16): ["ai.cua.create", "ai.cua.created", "ai.cua.env-driver", "ai.cua.home", "ai.cua.image.os", "ai.cua.image.tier", "ai.cua.image.variant", "ai.cua.kind", "ai.cua.mac", "ai.cua.managed", "ai.cua.spacesd", "cua.sandbox", "cua.sandbox.name", "cua.vmm.backend", "org.opencontainers.image.source", "org.opencontainers.image.version"]
fact3: ai.cua.home=Some("3c9dcbdcc7fa") sha256_12=3c9dcbdcc7fa match=true
fact3: SpaceCreateOptions label on container pasokon.b0.label=None
fact3: same label in CUA_HOME space-meta.json={"pasokon.b0.label":"from-space-create-options"}
fact3: spaces-credentials.json mode=-rw-------
fact3: ~/.cua after create: present=true entries=296 unchanged=true
fact3: ~/.cua after delete: unchanged_since_start=true
```
`ai.cua.home` is the first 6 bytes of SHA-256 of the `CUA_HOME` path in hex. A label passed in
`SpaceCreateOptions.labels` is stored in `$CUA_HOME/space-meta.json`, not on the Docker container.
`~/.cua` (the person's 24 Dec folder) was unchanged before/after create and delete (metadata snapshot
of all 296 entries identical). Note: with the default secure setting, the same `ai.cua.home` label
also appears on the separate `cua-runsc-helper` container (fact 10), so ownership must also require
`ai.cua.kind=sandbox` (only; `cua.sandbox=true` is also on sidecar containers).

Changes needed in backend-plan.md: A3 is confirmed (`ai.cua.home` = first 6 bytes of SHA-256 of
the CUA_HOME path in hex), but with Cua's default network protection the same label is also on
`cua-runsc-helper`; ownership must require `ai.cua.kind=sandbox` (or the
Space name), not only `ai.cua.home`; `cua.sandbox=true` is also on sidecar containers. SpaceCreateOptions labels never reach the container; they
live in `$CUA_HOME/space-meta.json`, so do not use them for ownership. `~/.cua` stayed unchanged.

## 4. Power

Command: `env ... ./target/debug/b0-spike fact4`. Wrote `/home/cua/pasokon-b0-persist.txt`
(marker read back), started `cua-fixtures start form` (window "CUA Fixture Form", pid 278).
```
fact4: memory before suspend: 196.4MiB / 2GiB
fact4: during suspend status=paused paused=true memory=196.4MiB / 2GiB
fact4: suspend->start file_same=true window_present=true start_rpc=80.82ms wait_total=92.28ms memory=196.6MiB / 2GiB
fact4: window after suspend->start title="CUA Fixture Form" pid=Some(278)
fact4: memory before Cua stop: 196.6MiB / 2GiB
fact4: Cua Spaces::stop report power=suspend state=suspended message=Suspended local:pasokon-b0-4 (its memory is kept, and still in use).
fact4: during Cua stop status=paused paused=true memory=196.5MiB / 2GiB
fact4: Cua stop->start file_same=true window_present=true start_rpc=103.41ms wait_total=112.98ms memory=196.6MiB / 2GiB
fact4: memory before real docker stop: 196.6MiB / 2GiB
fact4: docker stop exit=0 out=34d4196dd9ed
fact4: during real stop status=exited paused=false memory=0B / 0B
fact4: Cua Spaces::start after real stop report power=suspend state=running
fact4: real stop->start file_same=true window_present=false start_rpc=434.22ms wait_total=949.42ms memory=201MiB / 2GiB
```
Surprise: `Spaces::stop` on a `runc` container with a private `CUA_HOME` calls suspend (Docker pause),
not stop: report says `power=suspend`, memory stays ~196 MiB, file and window stay. Source:
`cua-daemon-core/src/local.rs` `power_control` returns `Stop` for containers only when
`managed::in_use()` (the built-in Linux VM exists in this `CUA_HOME`); otherwise it returns
`Suspend`. A real Docker stop made `docker stats` print `0B / 0B`; **that is what Docker prints for
any stopped container, so it does not measure memory freed**. The file survived across
`Spaces::start`, the window was gone, and ready took ~949ms.

Changes needed in backend-plan.md: A2 says Stop frees memory, but with a private CUA_HOME on
Docker Desktop `Spaces::stop` is a suspend (Docker pause; report `power=suspend`) because Cua's
built-in Linux runtime is absent (`managed::in_use()` false): memory is not freed, the window
stays. A real Docker stop is needed to close apps and actually release the container; after a real
`docker stop`, `Spaces::start` boots the container again (file kept, window gone, ~0.95s to desktop
ready). The 0B / 0B line from `docker stats` is not a measurement of memory freed.
Suspend->start takes ~0.1s and keeps file, window and ~196 MiB memory.

## 5. Tools

Command: `env ... ./target/debug/b0-spike fact5`. `DriverService.ListTools` saved to
`crates/b0-spike/fixtures/driver-tools.json` (contract_version 1, 38 tools). The image has
`xdotool` and `xev`, no `xinput`; passwordless `sudo` works for the `cua` user.

| Our tool | Exact Cua call (required args) | Result |
|---|---|---|
| get_desktop_state | DriverService.CallTool `get_desktop_state` (`{}` plus capture) | worked; returned display/window metadata |
| get_accessibility_tree | DriverService.CallTool `get_window_state` (`pid`, `window_id`, `include_accessibility_tree:true`, `include_screenshot:false`) | worked; 5 elements, tree contains Name/Notes/Subscribe/Color/Submit/Status |
| list_apps | DriverService.CallTool `list_apps` (`{}`) | worked; 59 apps, Chromium entry with launch_path `/usr/bin/chromium` |
| set_window_frame | DriverService.CallTool `set_window_frame` (`pid`, `window_id`, `x`, `y`, `width`, `height`) | **failed**: `effect: suspected_noop` ("window system reports another frame"), bounds unchanged. `WindowsService.SetWindowBounds` with the same target DID work: `(460,282,520,400)` |
| screenshot | ComputerService.Screenshot (`format=JPEG`, `quality`, `max_dimension`) | worked; 31,284 bytes, 960x600 |
| click | ComputerService.Pointer `Click` (`position`, `button=LEFT`, `count=1`) | worked; focused fixture Name entry |
| move_mouse | ComputerService.Pointer `Move` (`position`) | worked; delivered via XTest |
| drag | ComputerService.Pointer `Drag` (`from`, `to`, `button=LEFT`) | worked; focus_changed=true |
| scroll | ComputerService.Pointer `Scroll` (`position`, `delta_x`, `delta_y`, `unit=LINE`) | worked |
| type_text | ComputerService.Keyboard `Type` (`text`, `mode=KEYSTROKES`) | worked; fixture log shows entry_changed to `pasokon` |
| press_key | ComputerService.Keyboard `Press` (`key=KEY_ENTER`) | worked; fixture log shows entry_activate `pasokon` |
| get_screen_size | ComputerService.ListDisplays (`{}`) | worked; one display 1280x800 scale 1 |
| list_windows | WindowsService.ListWindows (`filter`) | worked; 1 window ("CUA Fixture Form") |
| launch_app | WindowsService.LaunchApp (`app.name=chromium`, `args=[local URL]`) | worked; pid 376, window "Untitled - Chromium" |
| focus_window | WindowsService.ActivateWindow (`window`) | worked; focused=true |
| browser_open | DriverService.CallTool `browser_prepare` (`session`, `allow_launch:true`, `profile.mode=isolated_new`) + `browser_cdp` `Page.navigate` (`session`, `target_id`, `tab_id`, `method`, `params.url`) | worked; active_url=http://127.0.0.1:18080/ |
| browser_state | DriverService.CallTool `get_browser_state` (`session`, `pid`, `window_id`) | worked; status ok, 1 tab, fixture page |
| browser_click | DriverService.CallTool `browser_cdp` `Input.dispatchMouseEvent` (`session`, `target_id`, `tab_id`, `method`, `params`, `delivery_mode=foreground`) mousePressed+mouseReleased | worked; focused Query input |
| browser_type | DriverService.CallTool `browser_cdp` `Input.insertText` (`session`, `target_id`, `tab_id`, `method`, `params.text`, `delivery_mode=foreground`) | worked; `#q` value read back `b0-browser` |
| browser_eval | DriverService.CallTool `browser_cdp` `Runtime.evaluate` (`session`, `target_id`, `tab_id`, `method`, `params.expression="1+1"`, `returnByValue:true`) | worked; result `2` |
| exec | ProcessService.StartProcess (`config.command`, `config.args`) | worked; exit 0, stdout `pasokon-b0-exec` |
| fs_write | FilesystemService.WriteFile (via `SpacesdClient::upload`, target path + bytes) | worked; 21 bytes, sha256 returned |
| fs_read | FilesystemService.ReadFile (via `SpacesdClient::download`, path) | worked; 21 bytes read back |
| fs_list | FilesystemService.ListDir (`path`, `depth`) | worked; 12 entries, target file present |
| fs_copy_in | FilesystemService.WriteFile (host bytes -> guest path; size checked <10 MiB) | worked; 23 bytes |
| fs_copy_out | FilesystemService.Stat then ReadFile (guest path -> host; size checked <10 MiB) | worked; 23 bytes, host matches |
| request_human_takeover | none (daemon) | not tested: no pasokon daemon in B0 |
| takeover_status | none (daemon) | not tested: no pasokon daemon in B0 |
| space_info | none (daemon) | not tested: no pasokon daemon in B0 |
| space_list | none (daemon) | not tested: no pasokon daemon in B0 |

Observations: there is no `get_accessibility_tree` driver tool; `get_window_state` is the tree tool.
Linux Chromium input via `browser_cdp` needs `delivery_mode: "foreground"`; background refuses.
`launch_app` returns before its window exists (poll `ListWindows`). The browser tools are all
`browser_cdp` calls except prepare/state, with `delivery_mode=foreground` for trusted input.
`get_screen_size` maps cleanly to `ComputerService.ListDisplays`.

Changes needed in backend-plan.md: fix section 7's mapping: `get_accessibility_tree` has no
driver tool of its own; use `get_window_state` with `include_accessibility_tree:true,
include_screenshot:false`. The driver `set_window_frame` tool returned `suspected_noop` on this
Linux desktop; `WindowsService.SetWindowBounds` worked, so the daemon should use that for
`set_window_frame` (or fall back to it). Browser tools map to `browser_prepare`,
`get_browser_state` and `browser_cdp` (`Page.navigate`, `Runtime.evaluate`,
`Input.dispatchMouseEvent`, `Input.insertText`); Linux Chromium trusted input requires
`delivery_mode:"foreground"`. `launch_app` returns before its window exists (poll `ListWindows`).
The four daemon tools stay daemon-side.

## 6. Video / JPEG

Command: `env ... ./target/debug/b0-spike fact6`. Raw `StreamService.OpenMedia` (not
`cua-spacesd-client::open_media`, which sends `bitrate=0, policy=0`) on the primary display, H.264,
`SESSION_POLICY_VIEW_ONLY`, while Chromium scrolled a long local page served from the image's
fixture HTTP server (`http://127.0.0.1:18080/pasokon-b0-long.html`, height 11200px; JS scroll every
150ms). 30s per setting:
```
fact6: config 960/12 1500kbps negotiated: codec=1 wire=2 fps=12 dim=960 bitrate=1500 policy=1 geometry=Some((960, 600))
fact6: 960/12 1500kbps: frames=206 keyframes=7 seconds=30.00 fps=6.87 total=3194435 bytes avg_kbps=852 over_184320=0
fact6: 960/12 1500kbps sizes key(n=7 median=36020 p95=39075 max=39075) other(n=199 median=14934 p95=19450 max=23922) frame_span=29.87s
fact6: 960/12 1500kbps RequestKeyframe->keyframe=11.4ms server_text_errors=0
fact6: 960/12 3000kbps: frames=203 keyframes=7 seconds=30.00 fps=6.77 total=3266949 bytes avg_kbps=871 over_184320=0
fact6: 960/12 3000kbps sizes key(n=7 median=35568 p95=37978 max=37978) other(n=196 median=14656 p95=21688 max=25268) frame_span=29.99s
fact6: 960/12 6000kbps: frames=202 keyframes=8 seconds=30.00 fps=6.73 total=3294034 bytes avg_kbps=878 over_184320=0
fact6: 960/12 6000kbps sizes key(n=8 median=35500 p95=37978 max=37978) other(n=194 median=14641 p95=21694 max=27099) frame_span=29.96s
fact6: 1600/15 1500kbps negotiated: codec=1 wire=2 fps=15 dim=1600 bitrate=1500 policy=1 geometry=Some((1280, 800))
fact6: 1600/15 1500kbps: frames=203 keyframes=7 seconds=30.00 fps=6.77 total=2576107 bytes avg_kbps=687 over_184320=0
fact6: 1600/15 1500kbps sizes key(n=7 median=41665 p95=43688 max=43688) other(n=196 median=11600 p95=16896 max=18813) frame_span=29.91s
fact6: 1600/15 3000kbps: frames=202 keyframes=7 seconds=30.00 fps=6.73 total=4920219 bytes avg_kbps=1312 over_184320=0
fact6: 1600/15 3000kbps sizes key(n=7 median=54804 p95=61336 max=61336) other(n=195 median=23076 p95=30913 max=33148) frame_span=29.87s
fact6: 1600/15 6000kbps: frames=203 keyframes=8 seconds=30.00 fps=6.77 total=4931135 bytes avg_kbps=1315 over_184320=0
fact6: 1600/15 6000kbps sizes key(n=8 median=54599 p95=62085 max=62085) other(n=195 median=22441 p95=31453 max=40131) frame_span=29.98s
```
All settings: 0 frames over 184320 bytes. RequestKeyframe RPC -> next key frame 11.4-12.9ms in every
run (measured at 5s into each run). Observed fps ~6.7-6.9, below the requested 12/15, because the
test page updated only every 150ms (Linux capture is damage-driven); the 1600/15 profile negotiated
`max_dimension=1600` but geometry stayed 1280x800 (display native).

Clip: `crates/b0-spike/fixtures/clip-960.h264` — 561,498 bytes, 5s from the 960/12/1500 run starting
on the first key frame, raw Annex B (`00 00 00 01` start code), under 2 MiB; from the test page only
(isolated Chromium full screen at 0,0 1280x800, no other window on top).

JPEG via `ComputerService.Screenshot`, `max_dimension=960`, tight loop 5s each:
```
fact6: jpeg 960 q=70: images=710 seconds=5.00 ips=141.95 dims=960x600 sizes(n=710 median=60393 p95=66655 max=67221)
fact6: jpeg 960 q=50: images=713 seconds=5.01 ips=142.40 dims=960x600 sizes(n=713 median=47142 p95=51747 max=51896)
fact6: jpeg 960 q=35: images=676 seconds=5.00 ips=135.09 dims=960x600 sizes(n=676 median=40260 p95=44022 max=44572)
```
### 6b. Still-screen check (fresh Space, no apps opened)

Command: `env ... ./target/debug/b0-spike fact6b` (separate run after fact6; nothing moving on
the desktop). Raw output:
```
fact6b: 1. attach first_keyframe_ms=31.5 frames_during_settle=1 keyframes=1 frames_stopped=true settle_wait_ms=2032
fact6b: 1. no-request 10s: frames=3 keyframes=3 fps=0.30 last_frame_at=7.21s
fact6b: 2. RequestKeyframe RPC try1: rpc_ms=5.8 rpc_ok=true keyframe_ms=7.9
fact6b: 2. RequestKeyframe RPC try2: rpc_ms=4.6 rpc_ok=true keyframe_ms=8.3
fact6b: 2. RequestKeyframe RPC try3: rpc_ms=3.6 rpc_ok=true keyframe_ms=8.4
fact6b: 2. RequestKeyframe RPC try4: rpc_ms=3.5 rpc_ok=true keyframe_ms=8.2
fact6b: 2. RequestKeyframe RPC try5: rpc_ms=3.6 rpc_ok=true keyframe_ms=8.3
fact6b: 2. summary keyframes_from_rpc=5/5
fact6b: 3. skipped: RPC in step 2 produced key frames
fact6b: 4. reopen try1: open_to_first_keyframe_ms=1.5 open_rpc_ms=37.4
fact6b: 4. reopen try2: open_to_first_keyframe_ms=1.3 open_rpc_ms=36.7
fact6b: 4. reopen try3: open_to_first_keyframe_ms=1.2 open_rpc_ms=36.6
```
1. Frames never fully stop on a still screen. After the attach keyframe and a 2s quiet period,
3 frames arrived in 10s (0.30 fps), all keyframes, last at 7.21s. Source (cua-spacesd-session
`media/session.rs:66-77,1139-1190`): `DEFAULT_IDLE_KEYFRAME_INTERVAL = 3s`; `refresh_if_idle()`
re-encodes the last frame as an IDR every 3s when no frame was sent, "not counted as a client
keyframe request". `CUA_ENV_MEDIA_IDLE_KEYFRAME_MS=0` disables it. Nothing on screen was moving;
the frames are periodic idle-refresh keyframes.
2. `StreamService.RequestKeyframe` RPC gave a new keyframe 5/5 times; 7.9-8.4ms is measured
from after the RPC returned (the timer starts after the call), so from sending it is about 12-14ms
(RPC itself 3.5-5.8ms); all within 5s.
3. Not tested: skipped because step 2's RPC produced keyframes every time. (Not needed.)
4. Reopen on still screen: OpenMedia + WebSocket attach took 36.6-37.4ms; first keyframe arrived
1.2-1.5ms after waiting began (3/3).

Changes needed in backend-plan.md: section 8's "a frame over 184,320 bytes is dropped, then
everything up to the next key frame, with one RequestKeyframe" holds, but note idle refresh sends
an IDR every 3s on a still desktop (~0.3 fps forever); the daemon must not mistake this for
activity for idle detection, and `CUA_ENV_MEDIA_IDLE_KEYFRAME_MS=0` can be set if a completely
silent still screen is wanted. Keyframe request from send is ~12-14ms (8ms after the RPC returns); attach keyframe ~1.5ms.


### 6c. Full motion (worst-case page)

Command: `caffeinate -i env ... ./target/release/b0-spike fact6c` (after fact 1's clean build; no
build running). Fresh Space, isolated Chromium full screen 1280x800 on a local page served by the
image fixture HTTP server; full-screen canvas redrawn in `requestAnimationFrame`, 8x8 colour-noise
blocks changed every redraw. 20s per setting, one at a time:
```
fact6c: browser window bounds=Some((0.0, 0.0, 1280.0, 800.0)) title="PASOKON B0 FULL MOTION - Chromium"
fact6c: page state before runs: Some((94, 1886.4, 1280, 800))
fact6c: 960/12 1500kbps base: negotiated codec=1 wire=2 fps_cap=12 dim_cap=960 bitrate=1500 geometry=Some((960, 600))
fact6c: 960/12 1500kbps base: frames=235 keyframes=235 wall_seconds=20.04 fps=11.73 frame_span=19.98s page_redraw_fps=60.0 (page canvas 1280x800)
fact6c: 960/12 1500kbps base: key(n=235 median=132698 p95=133332 max=178087) other(n=0 median=0 p95=0 max=0) over_184320=0 total_bytes=31208469 avg_kbps=12459 RequestKeyframe->keyframe=10.1ms
fact6c: 1600/15 3000kbps base: negotiated codec=1 wire=2 fps_cap=15 dim_cap=1600 bitrate=3000 geometry=Some((1280, 800))
fact6c: 1600/15 3000kbps base: frames=291 keyframes=291 wall_seconds=20.02 fps=14.53 frame_span=19.95s page_redraw_fps=60.0 (page canvas 1280x800)
fact6c: 1600/15 3000kbps base: key(n=291 median=101240 p95=101649 max=101905) other(n=0 median=0 p95=0 max=0) over_184320=0 total_bytes=29466499 avg_kbps=11774 RequestKeyframe->keyframe=15.0ms
```
Results: 960/12 reached 11.73 fps (cap 12) and 1600/15 reached 14.53 fps (cap 15); the page
itself redrew at 60.0 fps in both runs, so the page was not the bottleneck. Every frame in both
runs had `keyframe=true` (235/235 and 291/291; there were 0 non-key frames), and the average
bitrate was ~12,459 kbps and ~11,774 kbps respectively despite requesting 1500/3000 kbps; sizes
stayed under 184,320 bytes (max 178,087 at 960, 101,905 at 1600), so no half-bitrate repeat was
triggered. RequestKeyframe RPC latency 10.1ms / 15.0ms. No sleep gap: wall_seconds 20.04/20.02,
frame_span 19.98/19.95s.
Changes needed in backend-plan.md: the 184,320-byte frame cap is not reached even by a 60fps
8x8-noise full-screen page at either profile (max 178,087 B), but the requested `bitrate_kbps`
was not honored for full-motion frames (actual ~12 Mbps at both 1500 and 3000 kbps) and the
encoder marked every frame as a keyframe on this worst-case content; the daemon's "two oversized
frames lower the bitrate" rule would not fire on this evidence, and bandwidth/IPC pacing must rely
on frame size/rate limits, not the requested bitrate.

## 7. Held keys

Command: `caffeinate -i env -u CUA_SECURE_DEFAULT CUA_HOME=$CUA_HOME DO_NOT_TRACK=1 CUA_TELEMETRY=0 ./target/debug/b0-spike fact7`
(new private `CUA_HOME` under `$TMPDIR`, home label `7ae7fbd4123f`, Cua's default firewall; Space
runc/2GiB, fixture grid window). Every read/move/key/button call is checked (any failure ends the
fact); each pointer move waited for a new motion event in `grid.jsonl` within 3s and printed the
count. Raw output:
```
fact7: image tools: /usr/bin/xdotool, NO_XINPUT, /usr/bin/xev
fact7: grid fixture out=grid started (pid 226)
fact7: grid window pid=Some(226) bounds=(5,29,640,480) pointer=(325,269)
fact7: sent Shift down and left button down on one connection
fact7: dropped that connection without sending releases
fact7: after 1s pointer=(331.0,272.0) motion_events_before=1 motion_events_after=2 mods=["shift", "button1"]
fact7: after 10s pointer=(319.0,266.0) motion_events_before=2 motion_events_after=3 mods=["shift", "button1"]
fact7: new connection sent Shift up and left button up
fact7: after up actions pointer=(325.0,269.0) motion_events_before=4 motion_events_after=5 mods=[]
fact7: SUMMARY shift_down_1s=true button_down_1s=true shift_down_10s=true button_down_10s=true released_after_new_connection_up=true
fact7: after media down pointer=(327.0,271.0) motion_events_before=6 motion_events_after=7 mods=["shift", "button1"]
fact7: media socket downs confirmed mods=["shift", "button1"]
fact7: closed media socket without sending releases
fact7: after media close pointer=(323.0,267.0) motion_events_before=8 motion_events_after=9 mods=[]
fact7: after media socket close shift_still_down=false button_still_down=false mods=[]
fact7: after media release pointer=(325.0,269.0) motion_events_before=10 motion_events_after=11 mods=[]
fact7: after ComputerService release via new client mods=[] released=true
deleted local:pasokon-b0-7: Deleted local:pasokon-b0-7 (local sandbox pasokon-b0-7).
remove_helper_if_unused: removed helper 67d2b85d9039 67d2b85d9039
```
Part 1: **no**, neither Shift nor left button is released by dropping the ComputerService client
connection; both remain down after 1 s and after 10 s (new motion events showed
`mods=["shift", "button1"]` both times). The Up actions were sent from a new client opened after
the first was dropped, while reading/moving used a different client; both were released
(`mods=[]`).
Part 2 (media socket): OpenMedia was opened with input allowed; Shift down and left button down
sent as `InteractiveInput` text frames on `/media` were acknowledged and confirmed down
(`mods=["shift", "button1"]`). Closing that media socket without sending releases left **neither**
Shift nor left button down (`shift_still_down=false button_still_down=false mods=[]`): Cua's Linux
input session released them when the last socket/input worker closed. Releasing both through
ComputerService from a new client then confirmed them up (`mods=[]`). Checked image tools:
xdotool present, xinput absent; used grid window behaviour.
Changes needed in backend-plan.md: section 6's daemon-side held-input tracking and explicit
release on lease move / viewer close is still required for ComputerService-held input (Cua did
not clean it up on disconnect), and for the media path the daemon should not rely only on Cua's
socket-close release if it needs to release before closing; plan needs a held-button release path
for `Pointer` actions (`PointerDown`/`PointerUp`) as well as keys.

## 8. Viewer page

Command: `env ... ./target/debug/b0-spike fact8`. Minted two tickets with `SystemService.CreateViewerTicket`
(`view_only` default; `allow_activation` input), then ran a small axum proxy on `127.0.0.1` serving
the Space under `/x/<nonce>/` (HTTP and WebSocket). Raw output:
```
fact8: CreateViewerTicket view_only path_prefix_ok=true ticket_len=261 files=false expires_at=true
fact8: CreateViewerTicket input path_prefix_ok=true ticket_len=261 expires_at=true
fact8: axum proxy on http://127.0.0.1:64415/x/b018f60418a8b7eca0/
fact8: GET /x/b018f60418a8b7eca0/ -> status=303 location=Some("/x/b018f60418a8b7eca0/viewer/")
fact8: GET /x/b018f60418a8b7eca0/viewer/ -> status=200 type=Some("text/html; charset=utf-8") bytes=613 has_relative_script=true
fact8: assets viewer.js status=200 bytes=274692 css status=200 bytes=5407
fact8: absolute path literals in page/js=[]
fact8: grpc-web through prefix GetCapabilities http=200 grpc=Some("0") version=Some("0.28.1") os=Some("Ubuntu")
fact8: grpc-web through prefix ListDisplays http=200 grpc=Some("0") displays=Some(1)
fact8: grpc-web OpenMedia through prefix ok wire=2 policy=1 (requested AllowActivation=3) ws_path_has_media=true
fact8: /media via prefix session_opened ok session_matches=true policy="view_only"
fact8: /media via prefix first message=Ok(("video", Some((960, 600, 7524))))
fact8: view-only ticket media input send_ok=true result=Ok((false, Some("{\"code\":\"view_only\",\"current_geometry_epoch\":null,\"message\":\"interactive input is not available for this session\"}")))
fact8: view-only media input reached window=false
fact8: view-only ticket direct ComputerService.Pointer refused=true err=permission denied: a viewer ticket cannot call /cua.env.v1.ComputerService/Pointer (PermissionDenied)
fact8: input-ticket OpenMedia through prefix policy=3 ws_ok=true
fact8: input-ticket /media via prefix opened=true
fact8: input through open proxy send_ok=true ack=Ok((true, Some("null"))) reached_window=true
fact8: after proxy cut send_ok=true ack=Err("closed while waiting for input ack") reached_window=false input_stopped_at_once=true
fact8: after cut same ticket direct to Space port OpenMedia ok policy=3 ws_ok=true
fact8: direct media socket opened=true
fact8: direct after cut send_ok=true ack=Ok((true, Some("null"))) reached_window=true
```
Answers:
- Parts that hold: view-only input is refused (the Space clamps OpenMedia `AllowActivation` to
  `policy=1` view_only; media `interactive_input` is refused with `code: view_only`, "interactive
  input is not available for this session", and does not reach the window; a direct
  `ComputerService.Pointer` call with the view-only ticket is refused `PermissionDenied`, "a viewer
  ticket cannot call /cua.env.v1.ComputerService/Pointer"); input on the open media socket through
  the proxy stopped when the proxy cut its connections (next batch got no acknowledgement and did
  not reach the window, `input_stopped_at_once=true`); and the same viewer ticket still worked
  directly against the Space's own port afterwards (OpenMedia policy=3, direct `/media` socket
  opened, input reached the window).
- **Not proven, first checks of B4: that tickets can be revoked.** No revocation was tested; we
  only observed that cutting the proxy's connections did not stop the ticket working directly on
  the Space's port.
- **Not proven, first checks of B4: that the viewer page works in a real browser under the
  prefix.** No browser ran the page; index.html/viewer.js/index.css were fetched with an HTTP
  client and gRPC-Web/media were exercised with HTTP/WebSocket clients. The scan for absolute
  paths only sees single- and double-quoted literals, so it is not a complete proof that the page
  builds no absolute paths.
- Observed through the prefix: page 200 HTML (script `./viewer.js`), viewer.js 274692 bytes,
  index.css 5407 bytes; gRPC-Web GetCapabilities/ListDisplays returned grpc status 0; OpenMedia
  returned ws_path and `/media` WebSocket delivered H.264 video (960x600, 7524 B first frame).
Changes needed in backend-plan.md: section 8's plan to cut the viewer's connections and refuse its
nonce and cookie on hand-back is needed; B4 must still prove ticket revocation and the page in a
real browser under the prefix. A viewer ticket cannot call `ComputerService.Pointer`/`Keyboard` —
human input must go through the media socket `InteractiveInput` with a policy of at least
background/allow_activation, and the ticket's grant clamps the requested media policy.

## 9. Telemetry

Command: `env ... ./target/debug/b0-spike fact9` reads the lsof summaries saved by facts 2-5;
each sampled `lsof -nP -i -a -p <pid>` of the spike process every ~100ms.
```
fact9: fact2: samples=50 seconds=5.01 rate=9.99/s non_loopback_remotes=["185.199.110.154:443", "20.205.243.164:443"]
fact9: fact3: samples=35 seconds=3.50 rate=10.00/s non_loopback_remotes=["185.199.111.154:443", "20.205.243.164:443"]
fact9: fact4: samples=240 seconds=24.01 rate=10.00/s non_loopback_remotes=["185.199.110.154:443", "20.205.243.164:443"]
fact9: fact5: samples=81 seconds=8.10 rate=10.00/s non_loopback_remotes=["185.199.111.154:443", "20.205.243.164:443"]
fact9: total samples=406 over 40.61s; rate range 9.99-10.00/s
fact9: every non-loopback remote address seen in facts 2-5=["185.199.110.154:443", "185.199.111.154:443", "20.205.243.164:443"]
```
Every non-loopback remote address seen: `20.205.243.164:443` (resolves as `ghcr.io`) and
`185.199.110.154:443` / `185.199.111.154:443` (`pkg-containers.githubusercontent.com`, GitHub
Container Registry blob CDN); only `.110` and `.111` were seen, not `.108`-`.109`. They appear
during Space create (image resolution/check even though the image was local). No PostHog/telemetry
endpoint (`eu.i.posthog.com`) was seen with `DO_NOT_TRACK=1 CUA_TELEMETRY=0`. A failed `lsof`
invocation still counted as a sample in the 406 (the sampler records a sample even when the lsof
spawn/read fails), so successful samples may be slightly fewer.
What this method cannot see: UNIX-domain sockets (Docker socket, local Cua sockets), child processes
of the spike (lsof was only on the spike PID), hostnames (lsof -nP shows raw IPs; hostnames above
were inferred by DNS lookup afterwards), connections shorter than the ~100ms sampling interval,
and traffic blocked before a socket exists.
Changes needed in backend-plan.md: section 3's telemetry note is right that env vars must be set
before Cua starts; additionally Cua still contacts `ghcr.io` during local image resolution/create,
so "no network" is not true of Space creation even for a pre-pulled image (consider pinning by
image ID or allowing ghcr; not a telemetry request).

## 10. Network helper

Default (`CUA_SECURE_DEFAULT` unset) evidence captured before switching: creating a Space started a
second container `cua-runsc-helper` (id `238c19f6697e...`) alongside the Space. `docker inspect`:
```
Name /cua-runsc-helper  Image cua-vmm/helper:2
Labels {"ai.cua.created":"1798626859","ai.cua.home":"3c9dcbdcc7fa","ai.cua.kind":"helper","ai.cua.managed":"true"}
Memory 268435456  Privileged True  PidMode host  NetworkMode none  SecurityOpt ["label=disable"]
Binds ["/:/host"]  Mounts [("bind","/","/host",true)]
State running
```
It was created with the Space and was still running after the Space was deleted (it outlives the
Space). **The helper is shared by every Cua home on this Docker:** its `ai.cua.home` label only
names the home that created it (here `3c9dcbdcc7fa`), so the label does **not** prove it is ours.
It is identified by the exact name `cua-runsc-helper` and `ai.cua.kind=helper` (whatever its home
label); the spike's `remove_helper_if_unused()` removes it only when
`docker ps -a --filter label=ai.cua.managed=true` shows no other container from any home (running
or stopped), and removes nothing if any docker command fails. No `cua-t-*` network with our home
label remained after deleting Spaces.

With `CUA_SECURE_DEFAULT=0` set in the environment before every fact process: fact 2/3/4/5/10
all reported `helper_present=false`; after both Spaces in fact 10 were running, containers with
our home label were only `pasokon-b0-10a` and `pasokon-b0-10b`, and `networks_with_our_label=[]`
(no `cua-t-*` network). Fact 10 command/outputs:
```
fact10: CUA_HOME=... home_tag=3c9dcbdcc7fa CUA_SECURE_DEFAULT=0
fact10: after first Space starts: containers_with_our_home=["pasokon-b0-10a(015805e2d614,ba25cc7555f4)"] helper_present=false networks_with_our_label=[]
fact10: Space A container=015805e2d614 ip=172.17.0.3; Space B container=cb2aa23a123c ip=172.17.0.4; helper_present_after_second_space=false
fact10: networks with our home label after two Spaces=[]
fact10: probe: 192.168.65.254  host.docker.internal
fact10: probe: {"addr": "192.168.65.254", "banner": "pasokon-b0-host-loop", "host": "host.docker.internal", "port": 64572, "resolved": "192.168.65.254", "target": "host.docker.internal:127listener", "tcp_open": true}
fact10: probe: {"addr": "192.168.65.254", "banner": "pasokon-b0-host-any", "host": "host.docker.internal", "port": 64573, "resolved": "192.168.65.254", "target": "host.docker.internal:anylistener", "tcp_open": true}
fact10: probe: {"addr": "172.17.0.4", "banner_error": "timed out", "host": "172.17.0.4", "port": 3211, "resolved": "172.17.0.4", "target": "space-b:3211", "tcp_open": true}
fact10: after deleting both Spaces: containers_with_our_home=[] networks_with_our_label=[]
```
Inside Space A: `host.docker.internal` resolved to 192.168.65.254 and TCP connections opened to both
host listeners (loopback-only and 0.0.0.0 ports), and Space B's container address `172.17.0.4:3211`
opened a TCP connection (`tcp_open=true`; no banner because cua-spacesd is gRPC and sends none).
Only those two targets were probed.

From source (`libs/cua/crates/cua-vmm/src/network.rs`, `.../container/egress.rs`): with the
default secure mode, every container is policed by nftables rules written as root through that
privileged helper container (the helper is why it exists), runs without `CAP_NET_RAW`, has its
own MAC, and joins a per-tree Docker network `cua-t-<12hex>`; other trees' Spaces are on other
bridges and blocked. The compiled first-match rules block:
- cloud metadata endpoints always: `169.254.169.254/32`, `169.254.170.2/32`,
  `fd00:ec2::254/128`, `168.63.129.16/32`, `100.100.100.200/32` (`METADATA`);
- host aliases (Docker Desktop `192.168.65.254/1/2`, i.e. `host.docker.internal`/gateway;
  Lima `192.168.5.2`) and the host's own addresses, plus `fib daddr type local` — unless the
  `localhost` preset explicitly opens listed ports;
- daemon ports on host addresses/aliases;
- private and link-local ranges `10/8`, `172.16/12`, `192.168/16`, `169.254/16`, `fc00::/7`,
  `fe80::/10` unless `lan`; reserved `0/8`, `100.64/10`, `127/8`, `192.0.0/24`, `198.18/15`,
  `224/4`, `240/4`, `::1/128`, `::ffff:0:0/96`, `64:ff9b::/96`, `ff00::/8` always;
- other trees' Spaces always; only the Space's own tree subnet is allowed.
Thus the default would have blocked both our probes: `host.docker.internal`
(192.168.65.254) is a Docker Desktop host alias / host-local address, and Space B's
`172.17.0.4` is a private address (and another tree's Space); with `CUA_SECURE_DEFAULT=0`
both are open on the shared default bridge.

Changes needed in backend-plan.md: decide explicitly between Cua's secure default (adds the
shared privileged `cua-runsc-helper`, 256 MiB, host VM disk mounted at `/host`, host PID
namespace, outlives Spaces) and `CUA_SECURE_DEFAULT=0` (no helper, but Spaces can reach host
services via `host.docker.internal` and each other's container addresses). Plan section 3/A2
should count the helper's 256 MiB and its lifetime; also ownership filtering must require
`ai.cua.kind=sandbox`, not just `ai.cua.home` (`cua.sandbox=true` is also on sidecar containers). If we run with the default,
we must accept/name the helper privilege; if we run legacy, we need our own network isolation.

## 10b. Firewall on

Command: `caffeinate -i env -u CUA_SECURE_DEFAULT CUA_HOME=$CUA_HOME DO_NOT_TRACK=1 CUA_TELEMETRY=0 ./target/debug/b0-spike fact10b`,
new private `CUA_HOME` under `$TMPDIR` (`$TMPDIR/pasokon-b0-cua.ZQdoVI`, home label
`7ae7fbd4123f`), `runc`, 2 GiB, two Spaces A and B with the default network preset
(`CUA_SECURE_DEFAULT` unset). Raw output (temp path shortened):
```
fact10b: CUA_HOME=$TMPDIR/pasokon-b0-cua.ZQdoVI home_tag=7ae7fbd4123f CUA_SECURE_DEFAULT=unset
fact10b: host listeners on 127.0.0.1:63475 and 0.0.0.0:63476
fact10b: 1. both ready: A=pasokon-b0-10a ready_in=3.44s power=running B=pasokon-b0-10b ready_in=1.13s power=running
fact10b: 1. helper running: id=b95092aaa508 name=cua-runsc-helper image=cua-vmm/helper:2 kind=helper created_by_home_label=7ae7fbd4123f mem=2.246MiB / 256MiB status=running
fact10b: A cid=322565ad1f91 ip=10.239.7.2; B cid=7f6ad4b882d6 ip=172.26.242.2
fact10b: 2. probes from A (secure default):
fact10b: probe: {"error": "timed out", "host": "host.docker.internal", "port": 63475, "resolved": "192.168.65.254", "target": "host.docker.internal:looplistener", "tcp_open": false}
fact10b: probe: {"error": "timed out", "host": "host.docker.internal", "port": 63476, "resolved": "192.168.65.254", "target": "host.docker.internal:anylistener", "tcp_open": false}
fact10b: probe: {"error": "timed out", "host": "172.26.242.2", "port": 3211, "resolved": "172.26.242.2", "target": "space-b:3211", "tcp_open": false}
fact10b: 2. summary=[("host.docker.internal:looplistener", false), ("host.docker.internal:anylistener", false), ("space-b:3211", false)]
fact10b: 3. from A https://example.com exit=Some(0) out=example_http=200 time=0.243756 err=
fact10b: 3. from Mac SDK on 127.0.0.1 ports: A ok=true version=Some("0.28.1"); B ok=true version=Some("0.28.1")
fact10b: 4. docker stop A exit=0 out=322565ad1f91
fact10b: 4. Spaces::start A report power=suspend state=running ready_after=0.84s
fact10b: 4. A after real stop/start cid=322565ad1f91 ip=10.239.7.2
fact10b: 4. probes from A after real stop/start:
fact10b: probe: {"error": "timed out", "host": "host.docker.internal", "port": 63475, "resolved": "192.168.65.254", "target": "host.docker.internal:looplistener", "tcp_open": false}
fact10b: probe: {"error": "timed out", "host": "host.docker.internal", "port": 63476, "resolved": "192.168.65.254", "target": "host.docker.internal:anylistener", "tcp_open": false}
fact10b: probe: {"error": "timed out", "host": "172.26.242.2", "port": 3211, "resolved": "172.26.242.2", "target": "space-b:3211", "tcp_open": false}
fact10b: 4. summary=[("host.docker.internal:looplistener", false), ("host.docker.internal:anylistener", false), ("space-b:3211", false)]
fact10b: 5. Spaces::set_network A with NetworkSettings{preset:"localhost", localhost_ports:[63475]} applied=now enforcement=enforced point=nftables in the container engine's own network namespace, on the Space's bridge port (outside the container, runc and gVisor alike) summary="Allow this computer's localhost (ports 63475)" widenings=["Allows this computer's localhost (ports 63475)"] note=None
fact10b: 5. probes from A after set_network localhost port 63475:
fact10b: probe: {"banner": "pasokon-b0-host-loop", "host": "host.docker.internal", "port": 63475, "resolved": "192.168.65.254", "target": "host.docker.internal:looplistener", "tcp_open": true}
fact10b: probe: {"error": "timed out", "host": "host.docker.internal", "port": 63476, "resolved": "192.168.65.254", "target": "host.docker.internal:anylistener", "tcp_open": false}
fact10b: probe: {"error": "timed out", "host": "172.26.242.2", "port": 3211, "resolved": "172.26.242.2", "target": "space-b:3211", "tcp_open": false}
fact10b: 5. summary=[("host.docker.internal:looplistener", true), ("host.docker.internal:anylistener", false), ("space-b:3211", false)]
fact10b: 5. from A after localhost preset https://example.com exit=Some(0) out=example_http=200 time=0.133830 err=
deleted local:pasokon-b0-10a: Deleted local:pasokon-b0-10a (local sandbox pasokon-b0-10a).
deleted local:pasokon-b0-10b: Deleted local:pasokon-b0-10b (local sandbox pasokon-b0-10b).
fact10b: 6. containers with our home label after deleting A and B=[("b95092aaa508", "cua-runsc-helper", "helper", "7ae7fbd4123f")]
fact10b: 6. helper found by exact name cua-runsc-helper + ai.cua.kind=helper (whatever its home label): id=b95092aaa508 kind=helper created_by_home_label=7ae7fbd4123f
remove_helper_if_unused: removed helper b95092aaa508 b95092aaa508
fact10b: 6. remove_helper_if_unused removed=true
fact10b: 6. containers with our home label after helper removal=[]
fact10b: 6. new Space D=pasokon-b0-10d ready_in=1.03s power=running
fact10b: 6. helper came back: id=2c26a12d9467 name=cua-runsc-helper image=cua-vmm/helper:2 kind=helper created_by_home_label=7ae7fbd4123f mem=2.176MiB / 256MiB status=running
fact10b: 6. probes from new Space D (host listeners):
fact10b: probe: {"error": "timed out", "host": "host.docker.internal", "port": 63475, "resolved": "192.168.65.254", "target": "host.docker.internal:looplistener", "tcp_open": false}
fact10b: probe: {"error": "timed out", "host": "host.docker.internal", "port": 63476, "resolved": "192.168.65.254", "target": "host.docker.internal:anylistener", "tcp_open": false}
fact10b: 6. summary=[("host.docker.internal:looplistener", false), ("host.docker.internal:anylistener", false)]
deleted local:pasokon-b0-10d: Deleted local:pasokon-b0-10d (local sandbox pasokon-b0-10d).
fact10b: 7. containers with our home label after deleting D=[("2c26a12d9467", "cua-runsc-helper", "helper", "7ae7fbd4123f")]
fact10b: 7. helper labels ai.cua.home=7ae7fbd4123f ai.cua.kind=helper
remove_helper_if_unused: removed helper 2c26a12d9467 2c26a12d9467
fact10b: 7. remove_helper_if_unused removed=true
fact10b: 7. left containers_with_home=[] networks_with_home=[] cua_t_networks=[]
fact10b: 7. helper image left in place: exit=0 out=sha256:8b746435b07af7955217a4bc08057b3dabd629f1cea76f5efba1b4d94e71c115 33875 err=
remove_helper_if_unused: no cua-runsc-helper (ai.cua.kind=helper) found
```
Answers:
1. Yes: helper running (`cua-runsc-helper`, image `cua-vmm/helper:2`, `ai.cua.kind=helper`,
   `created_by_home_label=7ae7fbd4123f`, memory 2.246 MiB / 256 MiB); both Spaces reached desktop
   ready (A 3.44s, B 1.13s; A tree IP 10.239.7.2, B on a different tree IP 172.26.242.2).
2. Yes, blocked: from A, `host.docker.internal` timed out for both the loopback-only listener
   (port 63475) and the 0.0.0.0 listener (port 63476), and B's container address `172.26.242.2:3211`
   timed out; all three `tcp_open=false`.
3. Yes: from A, `https://example.com` returned HTTP 200 in 0.244s; from the Mac, the SDK reached
   both A and B on their 127.0.0.1 endpoints (`GetCapabilities` ok, version 0.28.1).
4. After real `docker stop A` (looked up via exact name + our home tag + `ai.cua.kind=sandbox`)
   and `Spaces::start A` (report power=suspend state=running, desktop ready in 0.84s; same
   container/IP 10.239.7.2), step 2 repeated: all three probes still blocked (`tcp_open=false`).
5. Yes, one port can be opened while others stay blocked, and it applies to running A with no new
   Space. Exact SDK option: `NetworkSettings { preset: "localhost", localhost_ports: vec![63475],
   ..Default::default() }` (the `localhost` preset includes internet plus the listed host loopback
   ports; `NetworkSettings` is passed as `SpaceCreateOptions.network_settings` at create, or via
   `Spaces::set_network(space_id, settings, false, false)` on an existing Space). On A,
   `set_network` returned `applied=now`, `enforcement=enforced`, `point=nftables in the container
   engine's own network namespace, on the Space's bridge port`, summary "Allow this computer's
   localhost (ports 63475)". After it, `host.docker.internal:63475` was open (banner
   `pasokon-b0-host-loop`), while `host.docker.internal:63476` and B `172.26.242.2:3211` stayed
   blocked; `https://example.com` still returned HTTP 200 (0.134s).
6. Yes: deleted A and B; the helper (`b95092aaa508`) was found by exact name `cua-runsc-helper`
   and `ai.cua.kind=helper` whatever its home label (`created_by_home_label=7ae7fbd4123f`);
   `remove_helper_if_unused()` removed it only when `ai.cua.managed` showed no other container.
   Created new Space `pasokon-b0-10d` (ready in 1.03s): the helper came back (`2c26a12d9467`,
   2.176 MiB / 256 MiB) and `host.docker.internal` was blocked again for both listeners
   (`tcp_open=false`).
7. Cleaned up: deleted D, `remove_helper_if_unused()` removed the helper (`removed=true`);
   `containers_with_home=[]`, `networks_with_home=[]`, `cua_t_networks=[]`; left image
   `cua-vmm/helper:2` (`sha256:8b746435b07af7955217a4bc08057b3dabd629f1cea76f5efba1b4d94e71c115`,
   33,875 bytes / 33.9kB) in place. Temp `CUA_HOME` removed afterwards; `docker ps -a` and the
   `~/.cua` listing were identical before and after the live runs.

Limits of this test: fact 10b tested TCP to `host.docker.internal` and to one Space on another
Docker network. It did **not** test the Mac's own network address, and it cannot say whether
Docker's bridge isolation or Cua's rules blocked the other Space. The helper is shared by every
Cua home on this Docker; `ai.cua.home` only names the home that created it, so it is not an
ownership proof and was never used as one (`remove_helper_if_unused()` finds it by exact name and
`ai.cua.kind=helper`, and removes it only when no other `ai.cua.managed=true` container from any
home exists; any failed docker command removes nothing and says so).

Changes needed in backend-plan.md: if the daemon keeps Cua's secure default, the helper is part
of the environment (one shared 256 MiB container per Docker/Cua home installation, outliving
Spaces, recreated with the next Space) and ownership must use `ai.cua.kind=sandbox` only (not
`cua.sandbox=true`, which sidecar containers also carry); per-Space localhost ports use
`NetworkSettings { preset: "localhost", localhost_ports: [...] }` via
`SpaceCreateOptions.network_settings` or `Spaces::set_network` (returns `applied=now`; refused
under `CUA_SECURE_DEFAULT=0`). Default protection blocks `host.docker.internal` and the other
Space while keeping public internet and the Mac's loopback SDK/daemon port working; B4/B7 should
also test the Mac's own LAN address and separate Docker isolation from Cua's rules.
