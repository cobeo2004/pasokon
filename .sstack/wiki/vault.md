---
summary: Saved logins and keys: the index, secret steps and recovery, drafts, room, the worker and what is still missing
paths: plugin/src/vault-protocol.ts, plugin/src/worker/vault/**, plugin/src/worker/requests/vault.ts, plugin/test-fixture/worker/vault.ts
updated: 27793e0
---

# Vault (saved logins and keys)

`plugin/src/vault-protocol.ts` holds the contract's types and constants, and `protocol.ts` re-exports it,
so both sides import from `protocol.ts`. The rules the worker checks are the comments there; the
numbers are `VAULT_LIMITS`. The worker's half is `plugin/src/worker/vault/`, called from the thin
`requests/vault.ts`; the stand-in is still `plugin/test-fixture/worker/vault.ts` with `vault: null`.

## What is where

| What | Where | Who reads it |
|---|---|---|
| State, rev, leftOver, empty approvals/grants | `Snapshot.vault` | every page |
| Names, notes, addresses, policy, last use, Totp flag | `credential.list` | the page, when `vault.rev` moves |
| The index `credentials` | `orca.secrets` | the worker |
| Saved secrets | `orca.secrets`, `credential:<id>` | the worker writes; the page reads one for Show |
| Changed secrets on their way | `orca.secrets`, `draft:0` to `draft:7` | the page writes; the worker deletes |

A secret is in no request, answer, Snapshot, post, log or error. The reason is the
[page key](orca-worker.md#who-may-act-as-the-person)'s: `orca plugin dev request` lets any shell
call a development plugin's worker, while it cannot read `orca.secrets`. So there is no request
that reveals a secret.

## What is stored

`credentials` is one JSON text: `{ v: 1, rows: IndexRow[] }`. A row is either
`{ state: 'saved', id, bytes, name, notes, policy, workspace, what, lastUsed, kept, pending }` or
`{ state: 'deleting', id }`. `bytes` is the UTF-8 length of the JSON text of that row's
`credential:<id>` StoredSecret; `pending` is the changed `SecretFields` on its way in; `kept` marks a
remove-workspace credential the person chose to keep. `version` is a whole number from 1: a new
credential has 1, every later save of it adds 1 (also one that changes only a secret, or repairs a
missing one), and nothing else changes it: not `lastUsed`, `kept` or a new workspace name. It is
checked when reading like the other fields and is never given to a page. Reading checks every field
of every row strictly, and two rows with the same id make the index not understood. No value is an empty index; anything else that is not a complete v1 index makes the vault
`unavailable` for good, and nothing is ever written over it. Setting names may be `__proto__` or
`constructor`, so records are built with `Object.fromEntries` and looked up with `Object.hasOwn`.

## Steps and why

Orca's store cannot list its keys and cannot change two keys at once, so the index write is the one
moment a change counts ("commit"):

- **Save.** (1) Write the index with the new row and the changed secret in `pending`; (2) write
  `credential:<id>`; (3) write the index with `pending: null`. When (1) worked the answer is ok, also
  when (2) or (3) fails; when (1) fails nothing was saved. Without a changed secret only (1) runs,
  with `pending: null`.
- **Delete.** (1) Write the index with the row as `deleting`; (2) delete `credential:<id>`; (3)
  write the index without the row. The same ok rule holds. A `leftOver` delete marks all its rows in
  one write (one commit) and removes them together.
- **Recovery.** Unfinished rows (`pending` set, or `deleting`) are finished at start, before any
  request, and after a failure again after 1 s, 5 s, then every 30 s. So a stop between two steps
  never leaves an old password beside new addresses, or a secret under an id nobody knows. Draft
  keys that could not be emptied at start, or a draft key the save could not delete, are retried
  with those rows.
- **Unknown index.** After an index write that failed or ran out of time nobody knows what is
  stored: the next change or list reads the index again first; if that read fails too, it answers as
  in the store rules below.

## Drafts

The eight fixed keys are emptied at start. A save with `secretsId` reads all eight at once
(`Promise.all`) and finds that id; a draft that does not parse is never a match, and none is
`draft_gone`. The draft's `fields.kind` must equal `what.kind`; absent fields keep the saved secret,
`totpSecret: null` takes it away, settings merge over saved values and keep only `what.keys`. A
saved secret that is missing or unreadable counts as nothing saved, so the person can type
everything again. After a good save the matched key is deleted only if it still holds that id, and
other drafts older than `DRAFT_STALE_MS` are deleted, if their key still holds them; another
page's draft is never deleted, also not by the later try of a key that could not be emptied at start. A
refused save leaves the draft for the page to delete.

## Room and limits

One credential's `SecretFields` JSON text stops at `VAULT_LIMITS.secretBytes` (32 KiB). In the store,
the index text plus all rows' `bytes` stop at `VAULT_LIMITS.storeBytes` (3 MiB), counted with a
pending secret both inside the index and as its saved `bytes`. The index is one value, and Orca
refuses a value over 65,536 characters (`INDEX_MAX_CHARS`, a pending secret included), so a list of
about 130 ordinary credentials, or 45 with long notes, is full before the 200-credential cap. Each
of the three is `too_large` with `NO_ROOM_MESSAGE`. Nothing is written before all checks pass. New
workspace names that would pass the limit are not saved.

Orca runs one plugin's store calls one after another, so a write that ran out of time here still
lands before any later call. The vault relies on that: nothing in it would notice an older index
landing last.

## Snapshot and requests

`Snapshot.vault` is `{ state, rev, approvals: [], grants: 0, leftOver }`. `rev` begins at the
worker's clock and rises by one at each change of the list or `leftOver`; the publisher posts it at
its usual 500 ms gap. `leftOver` groups saved rows with `kept: false` of workspaces Orca's complete,
non-empty, non-truncated list no longer has, ordered by name; before `ok` it is `[]`. When the list
changes, rows of a listed workspace get its new name in one write only if something differs.

`credential.list` is soft at the page key and reads the index fresh; `save`, `delete` and `leftOver`
are strict. While starting, those answer `not_ready`; while unavailable, or when the store fails
during the request, they answer `not_supported` with `NEEDS_SECRETS_MESSAGE`. Inputs take exact keys,
credential/draft/approval ids are 32 lower-case hex characters, and every refusal names its field
without repeating what was sent. `credential.answer` checks its input and answers `approval_ended`;
`credential.revoke` answers ok.

## Tests

Beside the code: origin/host/header and draft rules, secret merge, index parse, save/delete/list,
limits at the edge, drafts, workspace rename and `leftOver`, start retries, a loop stopping after
every store step, a store rig failing or hanging at each step, requests, `vault.rev` posts and the
credential privacy markers. `vault/store-rig.ts` is the memory-backed store rig.

## Not built yet

- No agent can use a credential yet: there is no service call, no approval, no Rust change, and
  `approvals` is always `[]` with `grants: 0`; `credential.answer` always says `approval_ended`.
- The pages and the stand-in were not changed in this slice (UI Engineering Lead has the pages
  branch); the stand-in still sends `vault: null` and says "This isn't here yet.".

## Known and accepted

A program that may write to pasokon's folder can change a development plugin and read the store, so
real logins wait until pasokon is installed properly. While a value is shown, whatever can see the
screen can see it.

## See next

[ui-architecture](ui-architecture.md) for how a request and the key travel,
[orca-worker](orca-worker.md) for the guard and the worker table.
