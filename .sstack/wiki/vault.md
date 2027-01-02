---
summary: Saved logins and keys: stored index and steps, view and form, drafts, approval card, Revoke, removed workspaces
paths: plugin/src/vault-protocol.ts, plugin/src/worker/vault/**, plugin/src/worker/requests/vault.ts, plugin/src/ui/panel/credentials/**, plugin/src/ui/view/approval/**, plugin/src/ui/view/surface/vault-secrets.ts, plugin/test-fixture/worker/vault.ts, plugin/test-fixture/worker/approvals.ts, plugin/test-fixture/vault-scenarios.ts, plugin/test-fixture/approval-scenarios.ts, crates/pasokon-core/src/vault/**, crates/pasokon-core/tests/vault/**
updated: 9140eac
---

# Vault (saved logins and keys)

The contract, the worker's store (`plugin/src/worker/vault/`, called from the thin `plugin/src/worker/requests/vault.ts`) and the pages' screens are built. `plugin/src/vault-protocol.ts` holds the types and constants, and `protocol.ts` re-exports it, so both sides import from `protocol.ts`. The rules the worker checks are the comments there; the numbers are `VAULT_LIMITS`.

## What is where

| What | Where | Who reads it |
|---|---|---|
| State, rev, leftOver, approvals and grants | `Snapshot.vault` | every page |
| Names, notes, addresses, policy, last use, Totp flag | `credential.list` | the page, when `vault.rev` moves |
| The index `credentials` | `orca.secrets` | the worker |
| Saved secrets | `orca.secrets`, `credential:<id>` | the worker writes; the page reads one for Show |
| Changed secrets on their way | `orca.secrets`, `draft:0` to `draft:7` | the page writes; the worker deletes |

A secret is in no request, answer, Snapshot, post, log or error. The reason is the [page key](orca-worker.md#who-may-act-as-the-person)'s: `orca plugin dev request` lets any shell call a development plugin's worker, while it cannot read `orca.secrets`. So there is no request that reveals a secret.

## What the sidebar shows

With `vault` null there is nothing of it; the real worker always sends a `vault`, while the stand-in starts without one. Else a `Credentials` button stands beside New computer, and the view takes the place of the computers, as the logs do (`plugin/src/ui/panel/credentials/credentials.ts:219`). The list is asked for when the view opens, when `vault.rev` moves, when contact is back, when the store turns ok and before an edit is sent; only the latest answer counts (`plugin/src/ui/panel/credentials/list.ts:18`). The form takes the list's place. A line says to use made-up values while `LOADED_FOR_DEVELOPMENT` is true (`plugin/src/ui/panel/credentials/words.ts:9`). The full tab has the approval card and nothing else.

A form over a saved credential says it was changed elsewhere, and keeps Save off, when a list shows it with another name, notes, scope, policy or `what` than it opened over: an old form would put "Always allow" back or drop a setting another window added. What its own save sent is no change, unless that save was refused (`plugin/src/ui/panel/credentials/form.ts:98`).

The list on show may be older than what is saved, so before an edit is sent the page asks for it again, and sends nothing if the credential is gone or changed, or no list came (`plugin/src/ui/panel/credentials/form.ts:102`, `plugin/src/ui/panel/credentials/save.ts:102`). The worker checks no version, so a save from another window between the two is not caught.

## The approval card

One part for both pages (`plugin/src/ui/view/approval/approval.ts:23`), over a pure model (`approval-model.ts`) and the rules for which is on show and how one ended (`approval-track.ts`, in the same folder). What must stay true: nothing is allowed by accident, or unread.

- The oldest question shows, `1 of 3` beside it. `agentLabel` and `target.text` are the agent's: text only, in a box of their own (`plugin/src/ui/view/approval/privacy.test.ts`).
- A target over 200 characters is cut in the middle, and both Allow buttons are off until Show all.
- A press acts only on the approval and text it began on; a button that appeared, moved, was uncovered or turned on takes none for 1 s, and the second click of a double-click none (`plugin/src/ui/view/approval/approval.ts:55`, `plugin/src/ui/view/approval/approval.ts:71`). Scrolling moves a button too, and no observer sees it, so a scroll listener measures again (`plugin/src/ui/view/approval/approval.ts:62`).
- That second click may come when the card is already gone. For 1 s after a click on the card, a press outside it within 8 px of that click is stopped: the picture takes control by a press (`plugin/src/ui/view/approval/approval.ts:78`).
- No line says what became of the credential: one that ends by itself says for 4 s that it ended, with why only for Take Control and for time (`plugin/src/ui/view/approval/approval-track.ts:30`). A Snapshot after lost contact says nothing of those that came and went.

## The one rule for a secret on the page

It is only ever the `value` of its own input, in the draft being written, and in the one answer being read: never an attribute, text, title, live region, log, error, storage, Snapshot or request. `plugin/src/ui/panel/credentials/privacy.test.ts` and the page check hold it. So:

- The form's model is told whether a field holds something and how long it is, not what
  (`plugin/src/ui/panel/credentials/form-model.ts`). The values are read only as the draft is written.
- Show reads one field of one credential, and an answer that comes after anything hid it is thrown
  away (`plugin/src/ui/panel/credentials/secret-field.ts:93`). One field shows at a time.
- A shown field hides after 30 s, on window blur, a hidden page or `pagehide`, lost contact, a save,
  and when the form or view is left (`plugin/src/ui/panel/credentials/secret-field.ts:41`). A fetched, unchanged value is then taken out; a fetched one the person edits counts as typed.
- Hide keeps the input: Chrome 159's Undo did not give back a value a script had put in and cleared
  (3 Jan 2027). Each form gets new inputs, since Undo did give back what was typed and deleted in the last one. The page checks try both again in whatever Chrome runs them.
- A paste ending in one line break loses it; one with a break inside is refused.

## What is stored

`credentials` is one JSON text: `{ v: 1, rows: IndexRow[] }`. A row is either `{ state: 'saved', id, version, bytes, name, notes, policy, workspace, what, lastUsed, kept, pending }` or `{ state: 'deleting', id }`. `bytes` is the UTF-8 length of the JSON text of that row's `credential:<id>` StoredSecret; `pending` is the changed `SecretFields` on its way in; `kept` marks a remove-workspace credential the person chose to keep. `version` is a whole number from 1: a new credential has 1, every later save of it adds 1 (also one that changes only a secret, or repairs a missing one), and nothing else changes it: not `lastUsed`, `kept` or a new workspace name. It is checked when reading like the other fields and is never given to a page. Reading checks every field of every row strictly, and two rows with the same id make the index not understood. No value is an empty index; anything else that is not a complete v1 index makes the vault `unavailable` for good, and nothing is ever written over it. Setting names may be `__proto__` or `constructor`, so records are built with `Object.fromEntries` and looked up with `Object.hasOwn`.

## Steps and why

Orca's store cannot list its keys and cannot change two keys at once, so the index write is the one moment a change counts ("commit"):

- **Save.** (1) Write the index with the new row and the changed secret in `pending`; (2) write
  `credential:<id>`; (3) write the index with `pending: null`. When (1) worked the answer is ok, also when (2) or (3) fails; when (1) fails nothing was saved. Without a changed secret only (1) runs, with `pending: null`.
- **Delete.** (1) Write the index with the row as `deleting`; (2) delete `credential:<id>`; (3)
  write the index without the row. The same ok rule holds. A `leftOver` delete marks in one write (one commit) only the rows the Snapshot counted and removes them together.
- **Recovery.** Unfinished rows (`pending` set, or `deleting`) are finished at start, before any
  request, and after a failure again after 1 s, 5 s, then every 30 s. So a stop between two steps never leaves an old password beside new addresses, or a secret under an id nobody knows. Draft keys that could not be emptied at start, or a draft key the save could not delete, are retried with those rows.
- **Unknown index.** After an index write that failed or ran out of time nobody knows what is
  stored: the next change or list reads the index again first (refreshing the Snapshot view when the rows differ, so `vault.rev` moves); if that fails too, it answers as in the store rules below.

## The draft's way from page to worker

1. The page takes a draft key that is empty or stale, writes a `StoredDraft` and reads it back: two
   windows can pick the same key.
2. It sends `credential.save` with the draft's `id` as `secretsId`, or null if no secret changed.
3. The worker finds that id among the eight keys (read all at once with `Promise.all`), checks the
   draft, merges it into `credential:<id>` and deletes the draft.
4. No key holds that id (two windows wrote to one key, or the worker started again): the save is
   `draft_gone`, and the page writes a new draft and repeats it once by itself.
5. A refused or unanswered save makes the page delete its draft, only if the stored `id` is still
   its own. The worker empties all eight keys when it starts.

A draft that does not parse is never a match. The draft's `fields.kind` must equal `what.kind`; absent fields keep the saved secret, `totpSecret: null` takes it away, settings merge over saved values and keep only `what.keys`. A saved secret that is missing or unreadable counts as nothing saved, so the person can type everything again. After a good save the matched key is deleted only if it still holds that id, and other drafts older than `DRAFT_STALE_MS` are deleted, if their key still holds them; another page's draft is never deleted, also not by the later try of a key that could not be emptied at start. A refused save leaves the draft for the page to delete. The keys are eight fixed names because Orca's secret store cannot list what it holds.

## Room and limits

Orca keeps 5 MiB of secrets for each plugin, shared with the page key, the remote tokens and the drafts, counted encrypted and in base64, a third more than the text. One credential's `SecretFields` JSON text stops at `VAULT_LIMITS.secretBytes` (32 KiB). In the store, the index text plus all rows' `bytes` stop at `VAULT_LIMITS.storeBytes` (3 MiB), counted with a pending secret both inside the index and as its saved `bytes`. The index is one value, and Orca refuses a value over 65,536 characters (`INDEX_MAX_CHARS`, a pending secret included), so a list of about 130 ordinary credentials, or 45 with long notes, is full before the 200-credential cap. Each of the three is `too_large` with `NO_ROOM_MESSAGE`. Nothing is written before all checks pass. New workspace names that would pass the limit are not saved.

Orca runs one plugin's store calls one after another, so a write that ran out of time here still lands before any later call. The vault relies on that: nothing in it would notice an older index landing last.

## Snapshot and requests

`Snapshot.vault` is `{ state, rev, approvals: [], grants: 0, leftOver }`. `rev` begins at the worker's clock and rises by one at each change of the list or `leftOver`; the publisher posts it at its usual 500 ms gap. `leftOver` groups saved rows with `kept: false` of workspaces Orca's complete, non-empty, non-truncated list no longer has, ordered by name; before `ok` it is `[]`. When the list changes, rows of a listed workspace get its new name in one write only if something differs.

`credential.list` is soft at the page key (where Orca cannot encrypt it still goes on, so the page can ask) and reads the index fresh; `save`, `delete`, `answer` and `leftOver` are strict: there, and where the store stopped working, they answer `not_supported`. `revoke` needs no key, because it only takes access away. While starting, `list`, `save`, `delete` and `leftOver` answer `not_ready`; while unavailable, or when the store fails during the request, they answer `not_supported` with `NEEDS_SECRETS_MESSAGE`. Inputs take exact keys, credential/draft/approval ids are 32 lower-case hex characters, and every refusal names its field without repeating what was sent. `credential.answer` checks its input and answers `approval_ended`; `credential.revoke` answers ok.

## What "session" means

An approval "for this session" covers one credential, on one computer, for exactly one target (address, host or command), until the service or the plugin restarts or the person presses Revoke. Saving or deleting the credential ends it, and ends its waiting question. The view counts them and has Revoke all, with no question (`plugin/src/ui/panel/credentials/grants.ts:15`). For a removed workspace it asks Keep, or Delete after a question, which is withdrawn when the count changes (`plugin/src/ui/panel/credentials/left-overs.ts:11`); the button that opens the view says so. Keep and Delete may wait for the page key, so each is sent with `still`: only while the count is the one that was on show (`plugin/src/ui/panel/credentials/left-overs.ts:83`).

A save that worked although its answer was lost looks like a new one that finds its name taken, so after a repeat, or a save that was not answered, the page asks for the list and saves what is typed into the credential just like it (`plugin/src/ui/panel/credentials/save.ts:124`).

## Trying it

The stand-in keeps a list and answers all six requests by the contract's rules (`plugin/test-fixture/worker/vault.ts:212`, `plugin/test-fixture/worker/approvals.ts:24`). Scenarios: `vault-*` and `approval-*` (`plugin/test-fixture/approval-scenarios.ts`). Acts: `vault`, `credential_used`, `credential_gone`, `approval` (ends by answer, time, Take Control of its computer, or a save or delete of its credential), `approval_end` and `left_over`.

## Tests

Beside the code: origin/host/header and draft rules, secret merge, index parse, save/delete/list, limits at the edge, drafts, workspace rename and `leftOver`, start retries, a loop stopping after every store step, a store rig failing or hanging at each step, edges of a full list and late drafts, requests, `vault.rev` posts and the credential privacy markers. `vault/store-rig.ts` is the memory-backed store rig.

## Not built yet

- No agent can use a credential yet: there is no service call, agent tool or Rust change. The
  worker's `approvals` is always `[]` and `grants` is 0, `credential.answer` checks its input and answers `approval_ended` because no question exists, and `credential.revoke` answers ok. So with the real worker no approval card or Revoke all ever shows; the removed-workspace question does, and `credential.leftOver` keep/delete works.

## One-time codes

`crates/pasokon-core/src/vault/totp.rs` turns a saved base32 authenticator secret into the 6-digit RFC 6238 SHA-1 code and the seconds left in its 30 s window; see [agent-browser](agent-browser.md) for filling it.

## Known and accepted

A program that may write to pasokon's folder can change a development plugin and read the store, so real logins wait until pasokon is installed properly. While a value is shown, whatever can see the screen can see it.

## See next

[ui-architecture](ui-architecture.md) for how a request and the key travel, [orca-worker](orca-worker.md) for the guard.
