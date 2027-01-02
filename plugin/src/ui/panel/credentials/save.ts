// Sends a save: the changed secrets go into a draft, the rest into the request, and a draft that was
// refused or not answered is taken out again. No secret is held here.

import type { Credential, CredentialDraft, DraftFields } from '../../../protocol.ts'
import type { Surface } from '../../view/surface/surface.ts'
import type { VaultSecrets } from '../../view/surface/vault-secrets.ts'

const NO_ROOM = 'Try again in a moment.'
const NOT_STORED = "Orca couldn't store that. Nothing was saved."
const UNANSWERED = "pasokon didn't answer, so this may not be saved. Save again to be sure."

export type SaveHost = {
  request: Surface['request']
  vault: Pick<VaultSecrets, 'putDraft' | 'dropDraft'>
  /** The list as it is now, or null when it was not given. */
  list: () => Promise<readonly Credential[] | null>
  /** Asked last before each save is sent: why it is not to be, or null. */
  stop?: () => Promise<string | null>
}

export type SaveOutcome =
  | { kind: 'saved' }
  /** The form was left before anything was asked. */
  | { kind: 'left' }
  /** `unanswered`: it may have been saved all the same. */
  | { kind: 'failed'; message: string; unanswered?: true }

type What = {
  id: string | null
  draft: CredentialDraft
  /** The changed secrets, read from their fields each time a draft is written; null when none is. */
  fields: () => DraftFields | null
  /** An earlier save of this form was not answered, so it may be there already. */
  unsure?: boolean
}

const failed = (message: string): SaveOutcome => ({ kind: 'failed', message })

/** An address or a host as the worker returns it: lower case, without the default port. */
function returned(what: Credential['what']): string[] {
  const url = (text: string) => {
    try {
      return new URL(text)
    } catch {
      return null
    }
  }
  if (what.kind === 'login') return what.allowedOrigins.map((line) => url(line)?.origin ?? line)
  if (what.kind === 'api_key') return what.allowedHosts.map((line) => url(`https://${line}`)?.host ?? line)
  return what.keys
}

/** What is used with the secret, which must be the same too. */
function beside(what: Credential['what']): string {
  if (what.kind === 'login') return JSON.stringify([what.username, what.totp])
  return what.kind === 'api_key' ? JSON.stringify([what.header.toLowerCase(), what.scheme]) : ''
}

/** Whether `now` is as `opened` was in all a person set. When it was last used is not theirs. */
export function unchanged(now: Credential, opened: Credential): boolean {
  const set = ({ name, notes, workspace, policy, what }: Credential) =>
    JSON.stringify([name, notes, workspace?.id ?? null, policy, what])
  return set(now) === set(opened)
}

/** Whether `saved` is what this draft asked for. */
export function isThis(saved: Credential, draft: CredentialDraft): boolean {
  const asked = new Set(returned(draft.what))
  const held = new Set(returned(saved.what))
  return (
    saved.name === draft.name &&
    saved.what.kind === draft.what.kind &&
    (saved.workspace?.id ?? null) === draft.workspaceId &&
    saved.policy === draft.policy &&
    saved.notes === draft.notes &&
    beside(saved.what) === beside(draft.what) &&
    asked.size === held.size &&
    [...asked].every((line) => held.has(line))
  )
}

export async function saveCredential(host: SaveHost, { id, draft, fields, unsure = false }: What, left: () => boolean): Promise<SaveOutcome> {
  /** Read and written at once, so nothing here holds what was typed. Null: no secret changed. */
  function write(): Promise<string | null> | null {
    const changed = fields()
    return changed && host.vault.putDraft(changed)
  }

  let to = id
  for (let again = false; ; again = true) {
    let secretsId: string | null = null
    const writing = write()
    if (writing) {
      try {
        secretsId = await writing
      } catch {
        return failed(NOT_STORED)
      }
      if (secretsId === null) return failed(NO_ROOM)
    }
    const drop = () => void (secretsId && host.vault.dropDraft(secretsId))
    const why = host.stop ? await host.stop() : null
    if (left()) {
      drop()
      return { kind: 'left' }
    }
    if (why !== null) {
      drop()
      return failed(why)
    }
    // The surface adds the page key.
    const answer = await host.request('credential.save', { id: to, draft, secretsId }).catch(() => null)
    if (!answer) {
      drop()
      return { kind: 'failed', message: UNANSWERED, unanswered: true }
    }
    if (answer.ok) return { kind: 'saved' }
    drop()
    const { code, message } = answer.error
    // Another window wrote over the draft, or the worker started again.
    if (code === 'draft_gone' && !again && secretsId && !left()) continue
    // An earlier try may have saved it and only its answer been lost. What is typed now is saved into
    // that one: the list can't tell whether its secret is the same.
    if (code === 'credential_name_taken' && (again || unsure) && to === null) {
      const same = (await host.list())?.find((saved) => isThis(saved, draft))
      if (same && !left()) {
        to = same.id
        continue
      }
    }
    return failed(message)
  }
}
