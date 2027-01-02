---
summary: Saved logins and keys: where secrets live, the view and form, the approval card, Revoke, removed workspaces
paths: plugin/src/vault-protocol.ts, plugin/src/worker/requests/vault.ts, plugin/src/ui/panel/credentials/**, plugin/src/ui/view/approval/**, plugin/src/ui/view/surface/vault-secrets.ts, plugin/test-fixture/worker/vault.ts, plugin/test-fixture/worker/approvals.ts, plugin/test-fixture/vault-scenarios.ts, plugin/test-fixture/approval-scenarios.ts
updated: 2a7b246
---

# Vault (saved logins and keys)

The contract and the pages' side are built; the worker's side is not. `plugin/src/vault-protocol.ts`
holds the types and constants, and `protocol.ts` re-exports it, so both sides import from
`protocol.ts`. The rules the worker has to check are the comments there; the numbers are `VAULT_LIMITS`.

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

## What the sidebar shows

With `vault` null, which is what the real worker sends, there is nothing of it. Else a
`Credentials` button stands beside New computer, and the view takes the place of the computers, as
the logs do (`plugin/src/ui/panel/credentials/credentials.ts:219`). The list is asked for when the
view opens, when `vault.rev` moves, when contact is back and when the store turns ok; only
the latest answer counts (`plugin/src/ui/panel/credentials/list.ts:18`). The form takes the list's
place. A line says to use made-up values while `LOADED_FOR_DEVELOPMENT` is true
(`plugin/src/ui/panel/credentials/words.ts:9`). The full tab has the approval card and nothing else.

A form over a saved credential says it was changed elsewhere, and keeps Save off, when a list shows it
with another name, notes, scope, policy or `what` than it opened over: an old form would put "Always
allow" back or drop a setting another window added. What its own save sent is no change, unless that
save was refused (`plugin/src/ui/panel/credentials/form.ts:180`).

## The approval card

One part for both pages (`plugin/src/ui/view/approval/approval.ts:21`), over a pure model
(`approval-model.ts`) and the rules for which is on show and how one ended (`approval-track.ts`, in
the same folder). What must stay true: nothing is allowed by accident, or unread.

- The oldest question shows, `1 of 3` beside it. `agentLabel` and `target.text` are the agent's:
  text only, in a box of their own (`plugin/src/ui/view/approval/privacy.test.ts`).
- A target over 200 characters is cut in the middle, and both Allow buttons are off until Show all.
- A press acts only on the approval and text it began on; a button that appeared, moved, was
  uncovered or turned on takes none for 1 s, and the second click of a double-click none
  (`plugin/src/ui/view/approval/approval.ts:53`, `plugin/src/ui/view/approval/approval.ts:64`).
- No line says what became of the credential: one that ends by itself says for 4 s that it ended,
  with why only for Take Control and for time (`plugin/src/ui/view/approval/approval-track.ts:30`).
  A Snapshot after lost contact says nothing of those that came and went.

## The one rule for a secret on the page

It is only ever the `value` of its own input, in the draft being written, and in the one answer
being read: never an attribute, text, title, live region, log, error, storage, Snapshot or request.
`plugin/src/ui/panel/credentials/privacy.test.ts` and the page check hold it. So:

- The form's model is told whether a field holds something and how long it is, not what
  (`plugin/src/ui/panel/credentials/form-model.ts`). The values are read only as the draft is written.
- Show reads one field of one credential, and an answer that comes after anything hid it is thrown
  away (`plugin/src/ui/panel/credentials/secret-field.ts:93`). One field shows at a time.
- A shown field hides after 30 s, on window blur, a hidden page or `pagehide`, lost contact, a save,
  and when the form or view is left (`plugin/src/ui/panel/credentials/secret-field.ts:41`). A fetched,
  unchanged value is then taken out; a fetched one the person edits counts as typed.
- Hide keeps the input: Chrome 159's Undo did not give back a value a script had put in and cleared
  (3 Jan 2027). Each form gets new inputs, since Undo did give back what was typed and deleted in
  the last one. The page checks try both again in whatever Chrome runs them.
- A paste ending in one line break loses it; one with a break inside is refused.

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
Saving or deleting the credential ends it, and ends its waiting question. The view counts them and has
Revoke all, with no question (`plugin/src/ui/panel/credentials/grants.ts:15`). For a removed
workspace it asks Keep, or Delete after a question, which is withdrawn when the count changes
(`plugin/src/ui/panel/credentials/left-overs.ts:11`); the button that opens the view says so.

A save that worked although its answer was lost looks like a new one that finds its name taken, so
after a repeat, or a save that was not answered, the page asks for the list and saves what is typed
into the credential just like it (`plugin/src/ui/panel/credentials/save.ts:117`).

## Trying it

The stand-in keeps a list and answers all six requests by the contract's rules
(`plugin/test-fixture/worker/vault.ts:212`, `plugin/test-fixture/worker/approvals.ts:24`). Scenarios:
`vault-*` and `approval-*` (`plugin/test-fixture/approval-scenarios.ts`). Acts: `vault`,
`credential_used`, `credential_gone`, `approval` (ends by answer, time, Take Control of its computer,
or a save or delete of its credential), `approval_end` and `left_over`.

## Not built yet

- The worker answers all six requests with `not_supported` and "This isn't here yet.", checks
  nothing of their input, and sends `vault: null` (`plugin/src/worker/requests/vault.ts`).
- No store in the worker and no agent tool, so no question is ever asked outside the stand-in.

## Known and accepted

A program that may write to pasokon's folder can change a development plugin and read the store, so
real logins wait until pasokon is installed properly. While a value is shown, whatever can see the
screen can see it.

## See next

[ui-architecture](ui-architecture.md) for how a request and the key travel,
[orca-worker](orca-worker.md) for the guard.
