---
summary: Saved logins and keys: where metadata and secrets live, the draft's way to the worker, soft and strict
paths: plugin/src/vault-protocol.ts, plugin/src/worker/requests/vault.ts, plugin/test-fixture/worker/vault.ts
updated: bad94ef
---

# Vault (saved logins and keys)

Only the contract is built. `plugin/src/vault-protocol.ts` holds its types and constants, and
`protocol.ts` re-exports it, so both sides import from `protocol.ts`. The rules the worker has to
check are the comments there; the numbers are `VAULT_LIMITS`.

## What is where

| What | Where | Who reads it |
|---|---|---|
| State, pending approvals, grant count, removed workspaces | `Snapshot.vault` | every page |
| Names, notes, addresses, policy, last use | `credential.list` | the page, when `vault.rev` moves |
| Saved secrets | `orca.secrets`, `credential:<id>` | the worker writes; the page reads one for Show |
| Changed secrets on their way | `orca.secrets`, `draft:0` to `draft:7` | the page writes; the worker deletes |

A secret is in no request, answer, Snapshot, post, log or error. The reason is the
[page key](orca-worker.md#who-may-act-as-the-person)'s: `orca plugin dev request` lets any shell
call a development plugin's worker, while it cannot read `orca.secrets`. So there is no request
that reveals a secret.

## The draft's way from page to worker

1. The page takes a draft key that is empty or stale, writes a `StoredDraft` and reads it back: two
   windows can pick the same key.
2. It sends `credential.save` with the draft's `id` as `secretsId`, or null if no secret changed.
3. The worker finds that id among the eight keys, checks the draft, merges it into
   `credential:<id>` and deletes the draft.
4. No key holds that id (two windows wrote to one key, or the worker started again): the save is
   `draft_gone`, and the page writes a new draft and repeats it once by itself.
5. A refused or unanswered save makes the page delete its draft, only if the stored `id` is still
   its own. The worker empties all eight keys when it starts.

The keys are eight fixed names because Orca's secret store cannot list what it holds.

## Room

Orca keeps 5 MiB of secrets for each plugin, shared with the page key, the remote tokens and the
drafts. It counts them encrypted and in base64, a third more than the text. So all
`credential:<id>` values together stop at `VAULT_LIMITS.storeBytes` (3 MiB of text): a save past that is `too_large` with `NO_ROOM_MESSAGE` and changes nothing.

## Soft and strict

`credential.list` is soft at the page key: where Orca cannot encrypt it still goes on, so the page
can ask. `save`, `delete`, `answer` and `leftOver` are strict: there, and where the store stopped
working after the start, they answer `not_supported`.
`revoke` needs no key, because it only takes access away.

## What "session" means

An approval "for this session" covers one credential, on one computer, for exactly one target
(address, host or command), until the service or the plugin restarts or the person presses Revoke.
Saving or deleting the credential ends it, and ends its waiting question.

## Not built yet

- The worker answers all six requests with `not_supported` and "This isn't here yet.", checks
  nothing of their input, and sends `vault: null` (`plugin/src/worker/requests/vault.ts`). The
  stand-in does the same (`plugin/test-fixture/worker/vault.ts`).
- No page draws anything of it: with `vault: null` a page shows nothing.
- No store, no approvals, no agent tool, and no working stand-in.

## Known and accepted

A program that may write to pasokon's folder can change a development plugin and read the store, so
real logins wait until pasokon is installed properly. While a value is shown, whatever can see the
screen can see it.

## See next

[ui-architecture](ui-architecture.md) for how a request and the key travel,
[orca-worker](orca-worker.md) for the guard.
