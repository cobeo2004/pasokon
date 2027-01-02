---
summary: Saved logins and keys: where metadata and secrets live, the sidebar's view and form, secret fields, the draft's way
paths: plugin/src/vault-protocol.ts, plugin/src/worker/requests/vault.ts, plugin/src/ui/panel/credentials/**, plugin/src/ui/view/surface/vault-secrets.ts, plugin/test-fixture/worker/vault.ts, plugin/test-fixture/vault-scenarios.ts, crates/pasokon-core/src/vault/**, crates/pasokon-core/tests/vault/**
updated: 971d4ef
---

# Vault (saved logins and keys)

The contract and the sidebar's screens are built; the worker's side is not. `plugin/src/vault-protocol.ts`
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
the logs do (`plugin/src/ui/panel/credentials/credentials.ts:203`). The list is asked for when the
view opens, when `vault.rev` moves, when contact is back and when the store turns ok; only
the latest answer counts (`plugin/src/ui/panel/credentials/list.ts:18`). The form takes the list's
place. A line says to use made-up values while `LOADED_FOR_DEVELOPMENT` is true
(`plugin/src/ui/panel/credentials/words.ts:9`). The full tab shows nothing of credentials.

## The one rule for a secret on the page

It is only ever the `value` of its own input, in the draft being written, and in the one answer
being read: never an attribute, text, title, live region, log, error, storage, Snapshot or request.
`plugin/src/ui/panel/credentials/privacy.test.ts` and the page check hold it. So:

- The form's model is told whether a field holds something and how long it is, not what
  (`plugin/src/ui/panel/credentials/form-model.ts`). The values are read only as the draft is written.
- Show reads one field of one credential, and an answer that comes after anything hid it is thrown
  away (`plugin/src/ui/panel/credentials/secret-field.ts:91`). One field shows at a time.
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
Saving or deleting the credential ends it, and ends its waiting question.

A save that worked although its answer was lost looks like a new one that finds its name taken, so
after a repeat, or a save that was not answered, the page asks for the list and saves what is typed
into the credential just like it (`plugin/src/ui/panel/credentials/save.ts:110`).

## Trying it

The stand-in keeps a list and answers list, save and delete by the contract's rules
(`plugin/test-fixture/worker/vault.ts:174`); the `vault-*` scenarios and the acts `vault`,
`credential_used` and `credential_gone` set states (`plugin/test-fixture/vault-scenarios.ts`).

## Not built yet

- The worker answers all six requests with `not_supported` and "This isn't here yet.", checks
  nothing of their input, and sends `vault: null` (`plugin/src/worker/requests/vault.ts`).
- No approval prompt, no Revoke, no question about a removed workspace's credentials: the stand-in
  answers those three "not here yet" too. No store in the worker and no agent tool.

## One-time codes

`crates/pasokon-core/src/vault/totp.rs` turns a saved base32 authenticator secret into the 6-digit RFC 6238 SHA-1 code and the seconds left in its 30 s window; see [agent-browser](agent-browser.md) for filling it.

## Known and accepted

A program that may write to pasokon's folder can change a development plugin and read the store, so
real logins wait until pasokon is installed properly. While a value is shown, whatever can see the
screen can see it.

## See next

[ui-architecture](ui-architecture.md) for how a request and the key travel,
[orca-worker](orca-worker.md) for the guard.
