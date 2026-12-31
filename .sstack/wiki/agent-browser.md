---
summary: The agent browser: our own Chromium in the desktop, the embedded Python CDP helper, five tools, privacy and survival
paths: crates/pasokon/src/daemon/desktop/browser/**, crates/pasokon/src/daemon/desktop/command/runner.rs, crates/pasokon/tests/agent/browser.rs, crates/pasokon/tests/live_docker/browser.rs
updated: 1cc1fd0
---

# Agent browser

pasokon drives its own Chromium inside the desktop through a small Python CDP helper. The probe report beside the 5c brief
(`probe-browser.md`) holds the measurements below; the Rust tools are in
`crates/pasokon/src/daemon/desktop/browser/` and the tools link from [agent-tools](agent-tools.md).

## Why not Cua's browser tools

- A browser that Cua's driver starts dies after about 5 idle minutes (between 300 and 360 s), `get_session`,
  `start_session` and `list_sessions` calls every 60 s do not keep it alive, and a pause/resume killed it about
  140-180 ms after resume (`probe-browser.md:7-13`, `probe-browser.md:40-58`, `probe-browser.md:63-84`).
- Cua's driver refused to bind our own existing browser profile without an existing-profile grant
  (`probe-browser.md:90-124`), and `end_session` lost a login cookie on an isolated named profile while closing the window
  preserved it (`probe-browser.md:126-149`).
- pasokon therefore never calls the driver's `browser_*` tools: it starts Chromium as a normal desktop program with its own
  profile and speaks CDP to it over the desktop's loopback (`crates/pasokon/src/daemon/desktop/browser/helper/chrome.py:9-12`,
  `crates/pasokon/src/daemon/desktop/browser/helper/cdp.py:23-52`).

## Starting Chromium and finding it again

- The profile is `/home/cua/.pasokon/browser`, created mode 0700 (`chrome.py:9-12`, `chrome.py:85-90`). A call reads
  `DevToolsActivePort` there and asks `http://127.0.0.1:<port>/json/version`; a working answer reuses that browser
  (`chrome.py:26-46`, `chrome.py:81-84`).
- Otherwise a process-wide `flock` on `.pasokon-lock` lets only one call start a browser: the second waits, rechecks
  the port and uses the one already started (`chrome.py:91-101`, `chrome.py:121-126`,
  `crates/pasokon/tests/live_docker/browser.rs:310-356`). After a hard stop, `SingletonLock` (and its socket and cookie
  links) and the old port file are removed only when the pid named by the lock is gone (`chrome.py:48-79`).
- It starts `/usr/bin/chromium --user-data-dir=/home/cua/.pasokon/browser --remote-debugging-address=127.0.0.1
  --remote-debugging-port=0 --no-first-run --no-default-browser-check about:blank` in its own session with all three
  standard streams on `/dev/null`, then waits up to 10 s for the port (`chrome.py:102-120`,
  `crates/pasokon/tests/live_docker/browser.rs:348-356`). The browser is detached, so it outlives the helper, a takeover
  and a pause (`chrome.py:110-111`).
- Tabs come from `/json/list`, only `type: "page"`, first as given; a tab id is 32 characters of `0-9A-F` and the first
  tab is used when `tabId` is absent (`chrome.py:128-151`, `helper/page.py:10-16`, `helper/page.py:107-119`). A new tab
  is one `Target.createTarget` on the browser endpoint (`chrome.py:153-178`).

## The control port and the helper

- Chromium binds the debugging port only to `127.0.0.1` with port 0 (`chrome.py:103-105`), and the helper only talks
  HTTP and WebSocket to `127.0.0.1` on the desktop (`chrome.py:15-24`, `cdp.py:23-40`). No forward or host port is
  opened: the live test checks `ss -ltn` inside the desktop and that the test process listens on no new Mac port
  (`crates/pasokon/tests/live_docker/browser.rs:357-377`).
- The helper is four standard-library Python files joined by `include_str!` into one program, run as
  `python3 -I -c <program>` (`crates/pasokon/src/daemon/desktop/browser/helper.rs:19-27`, `helper.rs:109-110`). One JSON
  request arrives on stdin and one JSON answer leaves on stdout; unexpected exceptions become a generic `backend` answer
  (`helper/main.py:5-35`). Nothing private is ever an argument or a file (`helper.rs:109-121`).
- It uses the command runner shared with `exec`: the runner takes command, limits, stream capture sizes and optional
  stdin bytes, writes stdin once after start and closes it, and kills by tag on cancel or a caller who leaves
  (`crates/pasokon/src/daemon/desktop/command/runner.rs:17-43`, `runner.rs:79-82`, `runner.rs:128-193`). The browser
  call allows 30 s (`helper.rs:28-30`, `helper.rs:111-116`).
- The CDP client does the WebSocket handshake, masked client frames, fragments, ping/pong and close, accepts answers up
  to 8 MiB, gives each command its deadline and sends no command twice (`helper/cdp.py:8`, `cdp.py:23-52`,
  `cdp.py:73-166`). `call_pair` puts two frames in one `sendall` before reading either answer, which is how mouse press
  and release leave together (`cdp.py:167-188`, `helper/page.py:136-151`).
- The helper's answer must arrive whole: any dropped byte, a nonzero exit or signal, a cut or empty or over-8-MiB
  stdout, or a malformed envelope is `backend_failed` (`helper.rs:123-140`, `helper.rs:143-165`). Dropped bytes are
  `handle.output_offset()` right after start plus `handle.dropped_bytes()` after the loop (`runner.rs:77`,
  `runner.rs:118-119`).

## The five tools

| Tool | Kind, turn | Arguments | Answer | Lines |
|---|---|---|---|---|
| `browser_open` | Change, take | `url`: `http`, `https` or `about:blank`, at most 8,192 bytes, no control characters; `newTab`? | `{tabId, url, title, loading}`; waits up to 10 s, still loading is not an error; no page is `invalid_input` "The page could not be opened." | `browser/open.rs:12-59`, `browser/helper.rs:32-60`, `helper/page.py:70-106` |
| `browser_state` | Read | `tabId`? | `{tabs: [{tabId, title, url}], page: {tabId, url, title, loading, text, elements, truncated}}`; before the first open `{tabs: [], page: null}`, without starting a browser | `browser/state.rs:12-107`, `helper/page.py:42-69`, `helper/page.py:107-129` |
| `browser_click` | Change, take | `tabId`?; `selector` or `x` with `y`; `button`?; `count`? 1 to 3 | `{x, y}`; brings the tab front, scrolls a selector into view, clicks its middle, refuses a covered element | `browser/click.rs:36-78`, `helper/page.py:130-152`, `helper/cdp.py:167-188` |
| `browser_type` | Change, take | `tabId`?; `selector`?; `text` at most 10,000 characters; `clear`?; `submit`? | `{}`; focuses the selector, clears first when asked, `Input.insertText`, Enter when submitting | `browser/type_text.rs:12-52`, `helper/page.py:153-171` |
| `browser_eval` | Change, take | `tabId`?; `script` at most 32,768 characters | `{value}` JSON at most 64 KiB, more is `file_too_large`; a thrown error is `{error}` at most 500 characters | `browser/eval.rs:12-65`, `helper/page.py:172-196` |

- `browser_state` returns visible text up to 32 KiB and up to 200 visible links, buttons, fields, `role` and
  `contenteditable` elements in page order with `{selector, role, name, value, x, y, width, height}`; the CSS selector
  finds exactly that element, coordinates are viewport CSS pixels, and `truncated` is true when text or elements were
  left out (`browser/state.rs:12-107`, `helper/page.py:42-69`, `helper/page.py:123-128`).
- A password input has `role: "password"` and `value: null`; `valueOf` returns null before reading its value
  (`helper/page.py:45`, `helper/page.py:47`), and Rust rejects a password element that carries a value
  (`browser/state.rs:93-104`).
- Fixed errors: no such element is `invalid_input` "There is no such element on the page."; a selector the browser
  cannot read is `invalid_input` "The request is not valid."; a gone tab is `invalid_input` "That tab is not open any
  more."; a covered target is `invalid_input` "Something covers that element."; 5 s without an answer (10 s for
  `Runtime.evaluate`) is `backend_failed` "The page does not answer. It may show a dialog: take a screenshot."
  (`helper.rs:32-60`, `helper.rs:143-165`, `helper/page.py:17-29`, `helper/page.py:190`).
- The four changing tools take the input turn and release the helper by tag when cancelled; `browser_state` is a read
  that also kills its helper on a cancel or a departed caller (`browser/helper.rs:62-101`,
  `crates/pasokon/src/daemon/desktop/call.rs:31-119`, `runner.rs:60-115`).

## What never leaves

- Password values never leave the page: the state script never reads them, Rust checks the answer, and the live test
  proves the serialised state has no password value and `value` is null (`helper/page.py:45-47`, `browser/state.rs:93-104`,
  `crates/pasokon/tests/live_docker/browser.rs:485-495`).
- Addresses, titles, page text, typed text, scripts, values and page answers go only on stdin and back to the calling
  agent; they are never a command argument or a file (`browser/helper.rs:109-121`,
  `crates/pasokon/tests/agent/browser.rs:369-421`). Errors are fixed sentences from fixed helper codes, and an answer that
  is broken, empty, too large or lost is the generic `backend_failed`
  (`browser/helper.rs:32-60`, `browser/helper.rs:123-165`, `helper/main.py:14-35`). The privacy child test puts a
  secret into rejected browser arguments and finds it in neither the error nor stderr
  (`crates/pasokon/tests/agent/privacy.rs:252-277`); no browser module logs anything.
- The probe report measured Cua's browser dying and its cookie loss; pasokon's own profile is ours only and never
  forwarded to this Mac (`probe-browser.md:7-13`, `probe-browser.md:90-149`, `chrome.py:9-12`, `chrome.py:103-105`).

## What survives a takeover, a pause and a stop

- Each call starts a short-lived helper and an existing Chromium keeps running; Chromium is detached in its own session,
  and taking control, pausing or closing the daemon kills the helper process by tag, not Chromium
  (`chrome.py:102-120`, `browser/helper.rs:62-101`, `runner.rs:60-115`). The live functional test covers open, state,
  click, type and submit, eval, a second tab, a tab closed by hand, a covered button, an element far down, the password
  rule, alert, a page that never finishes, a script that never returns with another tab still working, umlauts and an
  emoji, one browser from two concurrent opens, loopback-only `ss -ltn` and no new Mac listener
  (`crates/pasokon/tests/live_docker/browser.rs:290-604`).
- The live cookie test sets a persistent login cookie and a session cookie, waits 370 s with a person in control, and
  finds the page still open and both cookies after handing back and after a pause and start; after a stop and start the
  login cookie is still there and the page reopens on the same profile (`crates/pasokon/tests/live_docker/browser.rs:610-720`).
  Stopping removes the container and Chromium; the profile folder survives and stale lock and port files are cleaned
  before the next start (`chrome.py:65-79`, `chrome.py:95-101`, `chrome.py:110-120`).
