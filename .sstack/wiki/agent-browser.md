---
summary: The agent browser: our own Chromium in the desktop, the embedded Python CDP helper, five tools, privacy and survival
paths: crates/pasokon/src/daemon/desktop/browser/**, crates/pasokon/src/daemon/desktop/command/runner.rs, crates/pasokon/tests/agent/browser/**, crates/pasokon/tests/live_docker/browser/**
updated: 51b1018
---

# Agent browser

pasokon drives its own Chromium inside the desktop through a small Python CDP helper. The probe report beside the 5c brief
(`probe-browser.md`) holds the measurements below; the Rust tools are in
`crates/pasokon/src/daemon/desktop/browser/` and the tools link from [agent-tools](agent-tools.md). The `pasokon` CLI has
a command for each tool: `browser-open`, `browser-state`, `browser-click`, `browser-type` and `browser-eval`; see [cli-and-client](cli-and-client.md).

## Why not Cua's browser tools

- A browser that Cua's driver starts dies after about 5 idle minutes (between 300 and 360 s), `get_session`,
  `start_session` and `list_sessions` calls every 60 s do not keep it alive, and a pause/resume killed it about
  140-180 ms after resume (`probe-browser.md:7-13`, `probe-browser.md:40-58`, `probe-browser.md:63-84`).
- Cua's driver refused to bind our own existing browser profile without an existing-profile grant
  (`probe-browser.md:90-124`), and `end_session` lost a login cookie on an isolated named profile while closing the window
  preserved it (`probe-browser.md:126-149`).
- pasokon therefore never calls the driver's `browser_*` tools: it starts Chromium as a normal desktop program with its own
  profile and speaks CDP to it over the desktop's loopback (`crates/pasokon/src/daemon/desktop/browser/helper/chrome.py:9-13`,
  `crates/pasokon/src/daemon/desktop/browser/helper/cdp.py:28-51`).

## Starting Chromium and finding it again

- The profile is `/home/cua/.pasokon/browser`, created mode 0700 (`chrome.py:9-12`, `chrome.py:113-131`). A call reads
  `DevToolsActivePort` and asks `http://127.0.0.1:<port>/json/version`; it accepts that browser only when the path of `webSocketDebuggerUrl` equals the file's second line (`chrome.py:27-66`).
- Otherwise a process-wide `flock` on `.pasokon-lock` lets only one call start a browser: the second waits and then
  uses the one already started (`chrome.py:113-172`, `crates/pasokon/tests/live_docker/browser/start.rs:61-99`). Under
  the lock it waits up to 5 s for an alive browser with `find_port(wait=5.0)`; when it never answers, `browser_open`
  answers `no_answer` and never starts a second one (`chrome.py:130-136`, `helper/open.py:5-12`,
  `tests/agent/browser/helper_protocol.rs:146-191`). A live pid counts as our Chromium only when
  `/proc/<pid>/cmdline` has the exact `--user-data-dir=/home/cua/.pasokon/browser`
  argument; after a hard stop `SingletonLock`, its socket and cookie links, and the old port file are removed only when
  the lock no longer names our Chromium (`chrome.py:68-111`, `crates/pasokon/tests/live_docker/browser/start.rs:21-59`).
- It starts `/usr/bin/chromium --user-data-dir=/home/cua/.pasokon/browser --remote-debugging-address=127.0.0.1
  --remote-debugging-port=0 --no-first-run --no-default-browser-check about:blank` in its own session with all standard
  streams on `/dev/null`, then waits up to 10 s for the port (`chrome.py:137-166`,
  `crates/pasokon/tests/live_docker/browser/start.rs:91-96`). The browser is detached, so it outlives the helper, a
  takeover and a pause (`chrome.py:147-153`).
- Tabs come from `/json/list`, only `type: "page"`, first as given; a tab id is 32 characters of `0-9A-F` and the first
  tab is used when `tabId` is absent (`chrome.py:175-209`, `helper/state.py:89-100`). A new tab is one
  `Target.createTarget` on the browser endpoint (`chrome.py:221-246`). The tab list is read up to 64 MiB, so a page
  with a 1.2-million-character `location.hash` still lets `browser_state` work for another tab (`chrome.py:15-22`,
  `layout.rs:100-115`).

## The control port and the helper

- Chromium binds the debugging port only to `127.0.0.1` with port 0 (`chrome.py:140-142`), and the helper only talks HTTP
  and WebSocket to `127.0.0.1` on the desktop (`chrome.py:15-24`, `cdp.py:28-51`). No forward or host port is opened: the
  live test checks `ss -ltn` inside the desktop and that the test process listens on no new Mac port (`start.rs:97-125`).
- The helper is standard-library Python plus three JS scripts: `chrome.py`, `cdp.py`, `open.py`, `state.py`, `act.py`,
  `main.py` and `helper/js/{state,click,type}.js` are joined by `include_str!` into one `python3 -I -c <program>` call
  (`crates/pasokon/src/daemon/desktop/browser/helper.rs:19-40`, `helper.rs:132-133`). One JSON request arrives on stdin and
  one JSON answer leaves on stdout; exceptions become a generic `backend` answer (`helper/main.py:117-141`); nothing private
  is ever an argument or a file (`helper.rs:132-145`).
- It uses the command runner shared with `exec`: the runner takes command, limits, stream capture sizes, optional `kill_on_disconnect` and optional
  stdin bytes, writes stdin once after start and closes it, and kills by tag on cancel or a caller who leaves
  (`crates/pasokon/src/daemon/desktop/command/runner.rs:17-43`, `runner.rs:79-82`, `runner.rs:128-193`). The browser
  call allows 30 s (`helper.rs:41-43`, `helper.rs:134-145`).
- The CDP client does the WebSocket handshake, masked client frames, fragments, ping/pong and close, accepts answers up
  to 8 MiB, gives each command its deadline and sends no command twice (`helper/cdp.py:9`, `cdp.py:28-199`).
  `call_all` puts every frame of a batch in one `sendall` before reading replies, including mouse press and release and
  multi-click sequences (`cdp.py:202-233`, `helper/act.py:58-79`).
- The helper's answer must arrive whole: any dropped byte, a nonzero exit or signal, a cut or empty or over-8-MiB
  stdout, or a malformed envelope is `backend_failed` (`helper.rs:146-164`, `helper.rs:166-190`). Dropped bytes are
  `handle.output_offset()` right after start plus `handle.dropped_bytes()` after the loop (`runner.rs:77`,
  `runner.rs:118-119`).

## The five tools

| Tool | Kind, turn | Arguments | Answer | Lines |
|---|---|---|---|---|
| `browser_open` | Change, take | `url`: `http`, `https` or `about:blank`, at most 8,192 bytes, no control characters; `newTab`? | `{tabId, url, title, loading}`; waits up to 10 s, still loading is not an error; no page is `invalid_input` "The page could not be opened."; title at most 500 and url 8,192 characters | `browser/open.rs:12-64`, `helper.rs:45-51`, `helper/open.py:5-80` |
| `browser_state` | Read | `tabId`? | `{tabs: [{tabId, title, url}], page: {tabId, url, title, loading, text, elements, truncated}}`; before the first open `{tabs: [], page: null}` | `browser/state.rs:12-123`, `helper/js/state.js:1-244`, `helper/state.py:68-108` |
| `browser_click` | Change, take | `tabId`?; `selector` or `x` with `y`; `button`?; `count`? 1 to 3 | `{x, y}`; brings the tab front, scrolls a selector into view, clicks the middle of a rect that hits it, refuses a covered element | `browser/click.rs:36-78`, `helper/js/click.js:1-36`, `helper/act.py:31-95` |
| `browser_type` | Change, take | `tabId`?; `selector`?; `text` at most 10,000 characters; `clear`?; `submit`? | `{}`; focuses the selector, clears first when asked, `Input.insertText`, Enter when submitting | `browser/type_text.rs:12-52`, `helper/js/type.js:1-75`, `helper/act.py:97-135` |
| `browser_eval` | Change, take | `tabId`?; `script` at most 32,768 characters | `{value}` JSON at most 64 KiB, more is `file_too_large`; a thrown error is `{error}` at most 500 characters | `browser/eval.rs:12-65`, `helper/act.py:138-166` |

- `browser_state` waits up to 5 s when our Chromium is alive but busy, then `no_answer`; a failing `/json/list` is
  `no_answer`, and `tabs: []` means no browser of ours runs (`helper/state.py:68-77`, `chrome.py:52-66`,
  `tests/agent/browser/helper_protocol.rs:3-61`). It returns visible text up to 32 KiB and up to 200 visible links, buttons,
  fields, `role` and `contenteditable` elements in page order with `{selector, role, name, value, x, y, width, height}`;
  the selector finds exactly that element and coordinates are viewport CSS pixels (`helper/js/state.js:1-244`,
  `helper/state.py:5-65`).
- Page text, title, url, name and value are limited: text 32 KiB; name 200, value 1,000, title 500 and url 8,192
  characters, in state and tabs; cuts set `truncated`, and Rust rejects oversized answers
  (`main.py:4-7`, `main.py:27-30`, `state.py:5-88`, `helper/open.py:76-83`, `browser/state.rs:12-17`,
  `browser/state.rs:81-122`, `browser/open.rs:47-52`).
- A password input, or a field (input, textarea, select or `contenteditable`) whose `autocomplete` tokens include
  `current-password` or `new-password`, and anything inside it, has `role: "password"` and `value: null`; `textOf`
  returns nothing for it or for an element inside it and, for names, `aria-labelledby`, labels and page text, walks
  text nodes skipping password fields, `script`/`style` and, when rendered, hidden nodes (`state.js:22-105`, `state.js:201-202`, `browser/state.rs:102-120`).
- Clicking a selector uses `scrollIntoView({behavior: 'instant'})`, waits two animation frames (at most 300 ms),
  measures again and tries the middle of each `getClientRects()` box before refusing as covered
  (`click.js:11-34`, `act.py:5-7`, `act.py:31-53`, `helper_click.rs:3-60`, `layout.rs:47-61`). `count` 2 or 3 is
  press/release pairs with `clickCount` 1, 1, 2, 2 (3 the same way) in one write (`act.py:58-91`, `interact.rs:40-61`,
  `helper_protocol.rs:63-144`).
- With a selector, `browser_type` accepts only editable, enabled inputs, textareas or `contenteditable` and requires
  the focus before and after `clear`, and clears only when `canType(el)`; otherwise it is `invalid_input` "That
  element does not take text." and nothing is typed. Without a selector it keeps the old behavior (`type.js:1-75`,
  `act.py:97-135`, `interact.rs:63-141`).
- Only `browser_open` starts a browser; `browser_click`, `browser_type` and `browser_eval` without one are
  `invalid_input` "No page is open. Use browser_open first." (`helper/open.py:5-12`, `main.py:82-100`,
  `crates/pasokon/tests/live_docker/browser/start.rs:39-51`).
- Fixed errors: no such element is `invalid_input` "There is no such element on the page."; a selector the browser
  cannot read is `invalid_input` "The request is not valid."; a gone tab is `invalid_input` "That tab is not open any
  more."; a covered target is `invalid_input` "Something covers that element."; 5 s without an answer (10 s for
  `Runtime.evaluate`) is `backend_failed` "The page does not answer. It may show a dialog: take a screenshot."
  (`helper.rs:45-83`, `helper.rs:166-190`, `helper/main.py:55-79`, `helper/act.py:138-166`).
- The four changing tools take the input turn and release the helper by tag when cancelled; `browser_state` is a read
  that also kills its helper on a cancel or a departed caller (`browser/helper.rs:85-124`,
  `crates/pasokon/src/daemon/desktop/call.rs:31-119`, `runner.rs:60-115`).

## What never leaves

- Password values never leave the page: the state script returns null before reading them and `textOf` skips their
  text in names, labels, `aria-labelledby` targets and page text, Rust checks the answer, and the live test proves the
  serialised state has none of the secrets and `value` is null (`state.js:22-33`, `state.js:74-140`,
  `state.js:141-143`, `browser/state.rs:102-120`, `privacy.rs:8-60`).
- Every string decoded from CDP or `/json/list` is cleaned before it is measured or sent: each lone surrogate half
  becomes U+FFFD (`helper/main.py:10-24`, `helper/cdp.py:168`, `helper/chrome.py:22`, `helper/main.py:103-114`); the
  live surrogate page covers title, text, field value and eval value (`privacy.rs:61-84`).
- Addresses, titles, page text, typed text, scripts, values and page answers go only on stdin and back to the calling
  agent; they are never a command argument or a file (`browser/helper.rs:132-145`, `tests/agent/browser/stdin.rs:7-61`).
  Errors are fixed sentences from fixed helper codes, and an answer that is broken, empty, too large or lost is the
  generic `backend_failed` (`helper.rs:45-83`, `helper.rs:146-190`, `helper/main.py:117-141`). The privacy child test puts
  a secret into rejected browser arguments and finds it in neither the error nor stderr (`tests/agent/privacy.rs:252-278`);
  no browser module logs anything.
- The probe report measured Cua's browser dying and its cookie loss; pasokon's own profile is ours only and never
  forwarded to this Mac (`probe-browser.md:7-13`, `probe-browser.md:90-149`, `chrome.py:9-13`, `chrome.py:140-142`).

## What survives a takeover, a pause and a stop

- Each call starts a short-lived helper and an existing Chromium keeps running; Chromium is detached in its own session,
  and taking control, pausing or closing the daemon kills the helper process by tag, not Chromium (`chrome.py:147-153`,
  `browser/helper.rs:85-124`, `runner.rs:60-115`). The live functional test covers start, stale lock and port,
  loopback-only `ss -ltn`, no new Mac listener, open, state, click, type/submit, eval, late click, sizes and long redirect
  URL, a 1.2-million-character hash, second tab, tab closed by hand, covered button, far element, 8 far clicks after open,
  smooth scroll, wrapped link, double and triple click, typing into nothing with moving focus and readonly clear, the
  password and autocomplete rules in textareas, contenteditables, labels and page text, alert, a page that never finishes,
  a script that never returns with another tab still working, umlauts/emoji, a lone surrogate page, and `browser_*` before
  `browser_open` (`crates/pasokon/tests/live_docker/browser/tools.rs:10-38`, `start.rs:38-125`, `basic.rs:9-137`,
  `layout.rs:7-116`, `interact.rs:7-141`, `privacy.rs:7-84`, `dialogs.rs:9-104`).
- The live cookie test sets a persistent login cookie and a session cookie, waits 370 s with a person in control, and finds
  the page still open and both cookies after handing back and after a pause and start; after a stop and start the login
  cookie is still there and the page reopens on the same profile (`crates/pasokon/tests/live_docker/browser/cookies.rs:40-117`).
  Stopping removes the container and Chromium; the profile folder survives and stale lock and port files are cleaned before the next start (`chrome.py:68-111`, `chrome.py:130-136`, `chrome.py:147-172`).
