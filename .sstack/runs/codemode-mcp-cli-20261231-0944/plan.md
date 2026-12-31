# Code Mode: lead's plan (31 Dec)

Builds `decisions.md` beside this file. Starts after slices 5c (browser) and 5d (client and CLI) are merged.

## Measured on this Mac (trial with rquickjs 0.15.0, release build)
- Builds without bindgen (ready bindings for `aarch64-apple-darwin`), static, only `libSystem` linked. Trial binary 2.2 MB in all, 25 s first build.
- `while(true){}`, the same inside `try/catch/finally`, and a slow regular expression all stop at the time limit; `catch` never sees it.
- A stop flag set from outside ends the script even inside `try/catch`, also after an `await`.
- 32 MiB heap holds: huge array, growing array, 20 MB string. A script can catch "out of memory"; that is fine, the limit still holds. A caught one may be thrown as `null`, so the host names it `script_oom`.
- Deep recursion ends as an error at 512 KiB. A promise that never settles and `sleep` end when the host drops the run, and host work is dropped with it (nothing left alive).
- No `process`, `fetch`, `require`, `std` or `os` exist. The interrupt handler does not run while the script only waits, so the host needs its own timeout around the run as well.

## Choices
- **Engine:** `rquickjs =0.15.0`, `default-features = false`, features `std, futures, parallel`. No `loader`, `macro`, `bindgen`, `rust-alloc` or `allocator` (with those two the memory limit does nothing).
- **Thread:** a run gets its own thread with a current-thread runtime, so a busy script never holds up MCP messages or cancelling. Two ways to stop, always both: the flag read by the interrupt handler, and dropping the future.
- **Catalog:** one Rust table (name, category, description, example, result type) that `dispatch.rs` uses to find the handler, so a tool cannot exist in one place only. Argument schemas come from `schemars` (already in the lock) on the argument structs; the `.d.ts` lines are made from those schemas. Rejected: a hand-written list (drifts); asking the daemon for it (same binary, needs no service).
- **MCP:** `rmcp`, stdio only. Version is checked again when that spec is written; 3.17.1 is current, 3.4.1 is in the lock.
- **`pasokon run --out-dir <dir>`:** yes; attached pictures become files there. Without it the JSON says how many pictures there were and leaves them out.

## Gaps in the ticket, settled
1. **A person who takes and gives back control between two calls.** The daemon lets a call wait up to 10 s for the person, so a script could go on clicking on a desktop that has changed, without noticing. Every call from a script therefore carries the control number (lease epoch) from when the script started; the daemon refuses it with `human_in_control` when the number has moved. `space_info` and the takeover answers give the number. `requestHumanTakeover` moves the script on to the new one.
2. **One Space per run.** It is picked once at the start (`space_info`) and fixed, also when bindings change meanwhile.
3. **`requestHumanTakeover` with other calls running:** it waits for them, and new calls wait for it; otherwise the script would stop itself.
4. **A person takes control while the script only calculates or sleeps:** it stops at its next call. Nothing can touch the desktop before that.
5. Several notes from the person are joined with a line break into `humanNote`.

## Slices, one after another
| Slice | Holds | Needs |
|---|---|---|
| CM1 | tool table and schemas in the daemon, control number on calls, `pasokon tools list, search, describe` | 5c, 5d |
| CM2 | `src/codemode/`: engine, limits, host calls, errors, pictures; `pasokon run`; waiting for a person moves from `cli/` to `client/` | CM1 |
| CM3 | `src/mcp/`: stdio server, `search` and `execute`, `--mode direct`, picture blocks, cancelling, token budget test; live test; wiki page `codemode-and-mcp.md` | CM2 |
| B5 | setting `mcpMode` | CM3 |
| B6 | sandbox check in `pasokon doctor` | CM2 |

CM3 takes the place of 5e.
