// The stand-in's saved logins and keys: list, save, delete and what is left of a removed workspace, by
// the contract's rules, kept in memory and in the plugin's secrets. With no vault in the Snapshot it
// answers as a worker without one does. It is given made-up secrets only.

import {
  CREDENTIAL_SECRET_PREFIX,
  DRAFT_SECRETS,
  NO_ROOM_MESSAGE,
  VAULT_LIMITS,
  type Credential,
  type CredentialDraft,
  type DraftFields,
  type ErrorCode,
  type Result,
  type SecretFields,
  type StoredDraft,
  type StoredSecret,
  type Vault
} from '../../src/protocol.ts'
import { done, errorText, fail } from '../../src/ui/core/result.ts'
import type { Saved } from '../vault-scenarios.ts'
import type { Approvals } from './approvals.ts'
import { NEEDS_SECRETS } from './page-key.ts'
import type { Answer } from './requests.ts'
import type { State } from './state.ts'

export type VaultAct =
  | { do: 'vault'; state: Vault['state'] }
  | { do: 'credential_used'; id: string; target: string }
  /** As when another window deletes it. */
  | { do: 'credential_gone'; id: string }
  /** A removed workspace left this many; none of them takes its question away. */
  | { do: 'left_over'; workspaceId: string; name: string; count: number }

const notYet = () => fail<never>('not_supported', "This isn't here yet.")
const refuse = (code: ErrorCode) => fail<never>(code, errorText(code))
const keyOf = (id: string) => `${CREDENTIAL_SECRET_PREFIX}${id}`
const own = <T>(record: Record<string, T>, name: string): T | undefined =>
  Object.hasOwn(record, name) ? record[name] : undefined

/** Why nothing can be read or written now, or null. */
function closed(state: State): Result<never> | null {
  const vault = state.snapshot.vault
  if (!vault) return notYet()
  const refused = state.refused()
  if (refused) return refused
  if (vault.state === 'starting') return refuse('not_ready')
  return vault.state === 'unavailable' ? fail('not_supported', NEEDS_SECRETS) : null
}

function changed(state: State): void {
  state.snapshot.vault!.rev++
  state.publish()
}

/** The workspace a save names: the one already saved or one known here. Undefined for neither. */
function workspaceOf(state: State, id: string | null, old?: Credential): Credential['workspace'] | undefined {
  if (id === null) return null
  if (old?.workspace?.id === id) return old.workspace
  const { focused, spaces } = state.snapshot
  const known = [focused?.local ? focused : null, ...spaces.map((s) => s.workspace)].find((w) => w?.id === id)
  return known ? { id: known.id, name: known.name } : undefined
}

async function draftWith(state: State, id: string) {
  for (const key of DRAFT_SECRETS) {
    const text = await state.secrets.get(key)
    let draft: StoredDraft | null = null
    try {
      draft = text ? (JSON.parse(text) as StoredDraft) : null
    } catch {
      // Not a draft, and what the parser says of it would quote it.
    }
    if (draft?.id === id) return { key, fields: draft.fields }
  }
  return null
}

/** The secrets after a save, or null where one is missing or doesn't belong. */
function merged(what: CredentialDraft['what'], kept: SecretFields | null, sent: DraftFields | null): SecretFields | null {
  if (sent && sent.kind !== what.kind) return null
  if (what.kind === 'login') {
    const old = kept as Extract<SecretFields, { kind: 'login' }> | null
    const now = sent as Extract<DraftFields, { kind: 'login' }> | null
    const password = now?.password ?? old?.password
    const totp = now?.totpSecret === undefined ? (old?.totpSecret ?? null) : now.totpSecret
    return password ? { kind: 'login', password, totpSecret: totp?.replace(/[\s=]/g, '').toUpperCase() ?? null } : null
  }
  if (what.kind === 'api_key') {
    const token = (sent as { token?: string } | null)?.token ?? (kept as { token?: string } | null)?.token
    return token ? { kind: 'api_key', token } : null
  }
  const given = (sent as { values: Record<string, string> } | null)?.values ?? {}
  const old = (kept as { values: Record<string, string> } | null)?.values ?? {}
  if (Object.keys(given).some((name) => !what.keys.includes(name))) return null
  const values = what.keys.map((name) => [name, own(given, name) ?? own(old, name)] as const)
  return values.every(([, value]) => value) ? { kind: 'env_bundle', values: Object.fromEntries(values) as Record<string, string> } : null
}

/** What a list says of a credential's use: addresses in one form, as the worker returns them. */
function returned(what: CredentialDraft['what'], fields: SecretFields): Credential['what'] {
  if (what.kind === 'env_bundle') return what
  if (what.kind === 'api_key') {
    return { ...what, allowedHosts: [...new Set(what.allowedHosts.map((host) => new URL(`https://${host}`).host))] }
  }
  const allowedOrigins = [...new Set(what.allowedOrigins.map((origin) => new URL(origin).origin))]
  return { ...what, allowedOrigins, totp: fields.kind === 'login' && fields.totpSecret !== null }
}

type Input = { id: string | null; draft: CredentialDraft; secretsId: string | null }

async function save(state: State, approvals: Approvals, { id, draft, secretsId }: Input): Promise<Result<{ id: string }>> {
  const old = state.credentials.find((c) => c.id === id)
  if (id !== null && !old) return refuse('credential_not_found')
  const workspace = workspaceOf(state, draft.workspaceId, old)
  if (workspace === undefined || (old && old.what.kind !== draft.what.kind)) return refuse('invalid_input')
  if (workspace === null && draft.policy === 'auto_allow_workspace') return refuse('invalid_input')
  const name = draft.name.toLowerCase()
  const seenWith = (other: Credential) => !workspace || !other.workspace || other.workspace.id === workspace.id
  if (state.credentials.some((c) => c !== old && c.name.toLowerCase() === name && seenWith(c))) {
    return refuse('credential_name_taken')
  }
  if (!old && state.credentials.length >= VAULT_LIMITS.credentials) return fail('too_large', NO_ROOM_MESSAGE)

  const sent = secretsId === null ? null : await draftWith(state, secretsId)
  if (secretsId !== null && !sent) return refuse('draft_gone')
  const stored = old ? await state.secrets.get(keyOf(old.id)) : null
  const fields = merged(draft.what, stored ? (JSON.parse(stored) as StoredSecret).fields : null, sent?.fields ?? null)
  if (!fields) return refuse('invalid_input')

  const saved: Credential = {
    id: old?.id ?? crypto.randomUUID().replaceAll('-', ''),
    name: draft.name,
    notes: draft.notes,
    workspace,
    policy: draft.policy,
    lastUsed: old?.lastUsed ?? null,
    what: returned(draft.what, fields)
  }
  await state.secrets.set(keyOf(saved.id), JSON.stringify({ v: 1, fields } satisfies StoredSecret))
  if (sent) await state.secrets.delete(sent.key)
  state.credentials = [...state.credentials.filter((c) => c.id !== saved.id), saved]
  approvals.forget(saved.id)
  changed(state)
  return done({ id: saved.id })
}

/** Takes a credential and its secret, without publishing. */
async function forget(state: State, approvals: Approvals, id: string): Promise<void> {
  await state.secrets.delete(keyOf(id))
  state.credentials = state.credentials.filter((c) => c.id !== id)
  approvals.forget(id)
}

async function remove(state: State, approvals: Approvals, id: string): Promise<Result> {
  if (!state.credentials.some((c) => c.id === id)) return refuse('credential_not_found')
  await forget(state, approvals, id)
  changed(state)
  return done(null)
}

type LeftOver = { workspaceId: string; op: 'keep' | 'delete' }

async function leftOver(state: State, approvals: Approvals, { workspaceId, op }: LeftOver): Promise<Result> {
  const theirs = (entry: Vault['leftOver'][number]) => entry.workspaceId === workspaceId
  if (!state.snapshot.vault!.leftOver.some(theirs)) return refuse('invalid_input')
  if (op === 'delete') {
    for (const { id } of state.credentials.filter((c) => c.workspace?.id === workspaceId)) await forget(state, approvals, id)
  }
  state.snapshot.vault!.leftOver = state.snapshot.vault!.leftOver.filter((entry) => !theirs(entry))
  changed(state)
  return done(null)
}

function leave(state: State, { workspaceId, name, count }: Extract<VaultAct, { do: 'left_over' }>): Result {
  const vault = state.snapshot.vault
  if (!vault) return notYet()
  const others = vault.leftOver.filter((entry) => entry.workspaceId !== workspaceId)
  vault.leftOver = count > 0 ? [...others, { workspaceId, workspaceName: name, count }] : others
  state.publish()
  return done(null)
}

const byName = (a: Credential, b: Credential) =>
  a.name.toLowerCase().localeCompare(b.name.toLowerCase()) || a.id.localeCompare(b.id)

/** A scenario's credentials take the place of those there were, with their secrets. */
export async function loadVault(state: State, saved: Saved[]): Promise<void> {
  for (const { id } of state.credentials) await state.secrets.delete(keyOf(id))
  state.credentials = structuredClone(saved.map((s) => s.credential))
  for (const { credential, fields } of saved) {
    await state.secrets.set(keyOf(credential.id), JSON.stringify({ v: 1, fields } satisfies StoredSecret))
  }
}

export async function vaultAct(state: State, approvals: Approvals, act: VaultAct): Promise<Result> {
  if (act.do === 'left_over') return leave(state, act)
  if (act.do === 'vault') {
    const vault = state.snapshot.vault ?? { rev: 1, approvals: [], grants: 0, leftOver: [] }
    state.snapshot.vault = { ...vault, state: act.state }
    state.publish()
    return done(null)
  }
  const found = state.credentials.find((c) => c.id === act.id)
  if (!found || !state.snapshot.vault) return refuse('credential_not_found')
  if (act.do === 'credential_gone') return remove(state, approvals, act.id)
  found.lastUsed = { at: state.now(), target: act.target }
  changed(state)
  return done(null)
}

export function registerVault(answer: Answer, state: State, approvals: Approvals): void {
  answer('credential.list', () => closed(state) ?? done({ credentials: structuredClone(state.credentials).sort(byName) }))
  answer('credential.save', (input) => closed(state) ?? save(state, approvals, input))
  answer('credential.delete', ({ id }) => closed(state) ?? remove(state, approvals, id))
  answer('credential.answer', (input) => closed(state) ?? approvals.answer(input))
  answer('credential.revoke', () => closed(state) ?? approvals.revoke())
  answer('credential.leftOver', (input) => closed(state) ?? leftOver(state, approvals, input))
}
