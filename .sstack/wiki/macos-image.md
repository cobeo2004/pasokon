---
summary: Cua's macOS image and gateway download: pins, resumable hashed parts, progress, cancel and tests
paths: crates/pasokon/src/backend/lume/**, crates/pasokon/tests/lume_download/**, crates/pasokon/tests/live_lume_download.rs
updated: 220acec
---

# The macOS image download

The macOS backend needs Cua's macOS image and its network gateway in our own
`CUA_HOME` before it can create a Lume computer. This module does that download on its
own, resumably and with pinned hashes; nothing calls it yet (the Lume backend is the
next slice). The parts sit under `crates/pasokon/src/backend/lume/download/`, with
tests in `crates/pasokon/tests/lume_download/` and an ignored live test in
`crates/pasokon/tests/live_lume_download.rs`.

## What is fetched, and from where

- **Image:** GHCR `https://ghcr.io`, repository `trycua/macos`, manifest digest
  `sha256:7cb23670cad48a6723cf667bc63c444b83dc0c73756c23b614897127d5ba22ba`.
  The manifest has 301 layers and 67 different blobs. Each different layer is saved
  in Lume's cache shape so Lume uses it without downloading again:
  `<home>/lume-vms/cache/ghcr/trycua/sha256_<manifest hex>/sha256_<layer hex>`,
  mode 0600, its folders mode 0700.
- **Gateway package:** the pinned
  `cua-0.36.21-py3-none-macosx_11_0_arm64.whl` release asset (63,567,030 bytes,
  SHA-256 `2ff3e248…a8f3c4c`). Its part is `<home>/lume-download/<package hex>.part`.
  After its hash fits, the one member `cua/bin/cua-netgw` (20,961,392 bytes,
  SHA-256 `2f5dc665…edbf80`) is extracted with `/usr/bin/unzip -p`, checked, and
  written to `<home>/bin/cua-netgw` (mode 0755); the package is deleted. A gateway
  already there with the right hash is kept and made runnable again.
- The constants and `Source` (base URLs, pins, plain-http permission, test overrides)
  are in `pins.rs` (`Source::cua` at `crates/pasokon/src/backend/lume/download/pins.rs:110`).
  Layers and package parts are in `<home>/lume-download/`, on the same volume, so
  finishing a layer is a rename.

## How it is checked and kept safe

- The manifest is limited to 1 MiB and hashed against the pin before it is parsed;
  every layer digest is `sha256:` plus 64 lower-case hex, its size is 1 to 2 GiB, at
  most 1,000 layers are allowed and a repeated digest must have the same size. The
  manifest is saved in `lume-download/manifest.json` and its hash is checked again
  when it is read (`manifest.rs`).
- One download per home: `fetch` holds an exclusive `flock` on `lume-download/lock`
  until it ends, also when it is dropped or killed; a second one is `Busy` (`lock.rs`). The hash
  covers the bytes one download received, so two of them writing one part could
  install wrong bytes whose hash had fitted. The empty lock file stays.
- A finished layer with the right size counts as done without hashing. Otherwise
  the part already on disk is hashed, the request continues with
  `Range: bytes=<have>-`, and the new bytes are hashed while written in 1 MiB
  blocking-pool writes. A 206 must give the right start in `Content-Range`, a 200
  starts again at zero, and 416 throws the part away. At the end the
  size on disk and the SHA-256 must fit; the file is synced and renamed. A wrong hash
  or too many bytes throw the part away and count as a failed try; three of them for
  one file are `Corrupt` (`blob.rs`, `attempt.rs`).
- Nothing is followed: folders and files are made and opened with `O_NOFOLLOW`
  (`files.rs`), and a link, folder or other non-plain file in the way is `Blocked`
  and is never removed. A file with a second name (a hard link) is `Blocked` too.
  Atomic writes use a synced temporary file beside the target, removed again when the
  write fails or is dropped (`store.rs`). Parts and temporary files that a killed
  download left are deleted when a download is complete.
- `is_complete` reads the saved manifest and checks only the layer and gateway
  sizes; it hashes nothing and makes no request (`crates/pasokon/src/backend/lume/download/job.rs:177`).

## Requests, retries, room, progress and cancel

- The client is `reqwest` 0.12.28 with `rustls-tls` only, user agent `pasokon`,
  15 s connect and 60 s without a byte, no whole-request limit and at most 3
  redirects, https only (plain http only for test sources on 127.0.0.1). A token is
  fetched anonymously from `/token?scope=repository:<repo>:pull&service=ghcr.io`,
  kept until 30 s before `expires_in` (60 s when missing), fetched again once after
  a 401 or 403, never logged, and sent only to the registry origin, never to a
  redirect target (`registry.rs`, `token.rs`). A token answer that is refused or can't be
  read is asked again like any other failed request.
- Four files run at once, largest first, in a `JoinSet`. Errors wait 1, 2, 4, 8,
  then 15 s; any new byte resets the wait. `Unreachable` is returned only after no
  byte came for 10 minutes across all files; 404 and 410 are `Gone` at once.
- Before the first byte of the download, what is still missing (minus existing
  parts) plus 35 GB to unpack plus 5 GB kept free must fit in `statvfs(home)`;
  otherwise `NoRoom { needed, free }` (`room.rs`). Nothing missing needs no room. A full disk while writing is
  `NoRoom` too.
- Progress is `{ done, total }` over the different layers and the package, at most
  twice a second plus one final call, never over `total`. Bytes on disk at the
  start count at once; it goes down only when a part is thrown away.
- Cancel ends within 2 s with `Cancelled`, keeps parts and finished files, and
  dropping the future does the same because every task lives in the `JoinSet`
  (`watch.rs`, `job.rs`).

## Why not Lume's own download

In the spike three Lume pulls died after about 50 minutes with "The network
connection was lost" and started again from zero; its temporary `CFNetworkDownload`
files sat outside our home. Lume does reuse layer files placed in its cache folder,
so this module fetches the same pinned manifest and layer blobs itself into that
cache and the gateway into `$CUA_HOME/bin`. The spike facts are in
[cua-gotchas](cua-gotchas.md); the parts around it are in [architecture](architecture.md).

## Tests

`tests/lume_download/` runs a real small HTTP server on 127.0.0.1 and covers fresh
downloads, repeated digests, connection cuts with `Range` assertions, ignored
ranges, bad `Content-Range`, too many or too few bytes, wrong bytes once and three
times, 401 once and always, 404/410, 500s then good, redirects and plain-http
refusal, manifest failures, cancellation at each stage and a resumed fetch, a
dropped future, process-kill parts, blocked paths, room, progress, the no-byte
limit with shortened times, gateway failures and replacement, and file and folder
modes. The ignored `tests/live_lume_download.rs` fetches the real manifest, the
real smallest layer and the real gateway into a temporary home (never the whole
image and never the kept cache).
