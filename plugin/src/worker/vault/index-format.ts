// The types of the saved index, its strict parse and its one serialised form.

import type { Credential, SecretFields } from '../../vault-protocol.ts'

export type SavedRow = {
  state: 'saved'
  id: string
  version: number
  bytes: number
  name: string
  notes: string
  policy: Credential['policy']
  workspace: { id: string; name: string } | null
  what: Credential['what']
  lastUsed: Credential['lastUsed']
  kept: boolean
  pending: SecretFields | null
}

export type DeletingRow = { state: 'deleting'; id: string }

export type IndexRow = SavedRow | DeletingRow

export type StoredIndex = { v: 1; rows: IndexRow[] }

export const INDEX_KEY = 'credentials'

/** Orca refuses a longer value, counted as `length`, and the whole index is one value. */
export const INDEX_MAX_CHARS = 65_536

export const emptyIndex = (): StoredIndex => ({ v: 1, rows: [] })

export const isHexId = (value: unknown): value is string =>
  typeof value === 'string' && /^[0-9a-f]{32}$/.test(value)

export const utf8ByteLength = (text: string): number => new TextEncoder().encode(text).length

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === 'object' && value !== null && !Array.isArray(value)

const hasExactKeys = (value: Record<string, unknown>, keys: readonly string[]): boolean =>
  Object.keys(value).length === keys.length && keys.every((key) => Object.hasOwn(value, key))

const isStringArray = (value: unknown): value is string[] =>
  Array.isArray(value) && value.every((item) => typeof item === 'string')

const parseWorkspace = (value: unknown): { id: string; name: string } | null | undefined => {
  if (value === null) return null
  if (!isRecord(value) || !hasExactKeys(value, ['id', 'name'])) return undefined
  const { id, name } = value
  if (typeof id !== 'string' || id.length === 0 || typeof name !== 'string') return undefined
  return { id, name }
}

const parseWhat = (value: unknown): Credential['what'] | null => {
  if (!isRecord(value) || typeof value.kind !== 'string') return null
  const { kind } = value
  if (kind === 'login') {
    if (!hasExactKeys(value, ['kind', 'allowedOrigins', 'username', 'totp'])) return null
    const { allowedOrigins, username, totp } = value
    if (!isStringArray(allowedOrigins) || allowedOrigins.length === 0) return null
    if (typeof username !== 'string' || typeof totp !== 'boolean') return null
    return { kind: 'login', allowedOrigins: [...allowedOrigins], username, totp }
  }
  if (kind === 'api_key') {
    if (!hasExactKeys(value, ['kind', 'allowedHosts', 'header', 'scheme'])) return null
    const { allowedHosts, header, scheme } = value
    if (!isStringArray(allowedHosts) || allowedHosts.length === 0) return null
    if (typeof header !== 'string' || typeof scheme !== 'string') return null
    return { kind: 'api_key', allowedHosts: [...allowedHosts], header, scheme }
  }
  if (kind === 'env_bundle') {
    if (!hasExactKeys(value, ['kind', 'keys'])) return null
    if (!isStringArray(value.keys) || value.keys.length === 0) return null
    return { kind: 'env_bundle', keys: [...value.keys] }
  }
  return null
}

const parseValues = (value: unknown): Record<string, string> | null => {
  if (!isRecord(value)) return null
  const entries: [string, string][] = []
  for (const [key, item] of Object.entries(value)) {
    if (typeof item !== 'string') return null
    entries.push([key, item])
  }
  return Object.fromEntries(entries)
}

const parseSecretFields = (value: unknown): SecretFields | null => {
  if (!isRecord(value) || typeof value.kind !== 'string') return null
  if (value.kind === 'login') {
    if (!hasExactKeys(value, ['kind', 'password', 'totpSecret'])) return null
    const { password, totpSecret } = value
    if (typeof password !== 'string') return null
    if (totpSecret !== null && typeof totpSecret !== 'string') return null
    return { kind: 'login', password, totpSecret }
  }
  if (value.kind === 'api_key') {
    if (!hasExactKeys(value, ['kind', 'token'])) return null
    if (typeof value.token !== 'string') return null
    return { kind: 'api_key', token: value.token }
  }
  if (value.kind === 'env_bundle') {
    if (!hasExactKeys(value, ['kind', 'values'])) return null
    const values = parseValues(value.values)
    if (values === null) return null
    return { kind: 'env_bundle', values }
  }
  return null
}

const parseLastUsed = (value: unknown): Credential['lastUsed'] | undefined => {
  if (value === null) return null
  if (!isRecord(value) || !hasExactKeys(value, ['at', 'target'])) return undefined
  const { at, target } = value
  if (typeof at !== 'number' || !Number.isFinite(at) || typeof target !== 'string') return undefined
  return { at, target }
}

const parseRow = (value: unknown): IndexRow | null => {
  if (!isRecord(value) || typeof value.state !== 'string') return null
  if (value.state === 'deleting') {
    if (!hasExactKeys(value, ['state', 'id']) || !isHexId(value.id)) return null
    return { state: 'deleting', id: value.id }
  }
  if (value.state !== 'saved') return null
  if (
    !hasExactKeys(value, [
      'state', 'id', 'version', 'bytes', 'name', 'notes', 'policy',
      'workspace', 'what', 'lastUsed', 'kept', 'pending'
    ])
  ) return null
  const { id, version, bytes, name, notes, policy, kept } = value
  if (!isHexId(id)) return null
  if (typeof version !== 'number' || !Number.isInteger(version) || version < 1) return null
  if (typeof bytes !== 'number' || !Number.isInteger(bytes) || bytes < 0) return null
  if (typeof name !== 'string' || typeof notes !== 'string') return null
  if (policy !== 'ask_per_session' && policy !== 'auto_allow_workspace') return null
  const workspace = parseWorkspace(value.workspace)
  if (workspace === undefined) return null
  const what = parseWhat(value.what)
  if (what === null) return null
  const lastUsed = parseLastUsed(value.lastUsed)
  if (lastUsed === undefined) return null
  if (typeof kept !== 'boolean') return null
  let pending: SecretFields | null = null
  if (value.pending !== null) {
    pending = parseSecretFields(value.pending)
    if (pending === null || pending.kind !== what.kind) return null
  }
  return { state: 'saved', id, version, bytes, name, notes, policy, workspace, what, lastUsed, kept, pending }
}

/** The parsed index, or null for anything that is not fully a v1 index. */
export function parseIndex(text: string): StoredIndex | null {
  let value: unknown
  try {
    value = JSON.parse(text)
  } catch {
    return null
  }
  if (!isRecord(value) || !hasExactKeys(value, ['v', 'rows'])) return null
  if (value.v !== 1 || !Array.isArray(value.rows)) return null
  const rows: IndexRow[] = []
  const ids = new Set<string>()
  for (const raw of value.rows) {
    const row = parseRow(raw)
    if (row === null || ids.has(row.id)) return null
    ids.add(row.id)
    rows.push(row)
  }
  return { v: 1, rows }
}

/** Writes rows in one key order, so equal indexes always have equal text and bytes. */
export function serializeIndex(index: StoredIndex): string {
  const rows = index.rows.map((row) => {
    if (row.state === 'deleting') return { state: 'deleting', id: row.id }
    return {
      state: 'saved',
      id: row.id,
      version: row.version,
      bytes: row.bytes,
      name: row.name,
      notes: row.notes,
      policy: row.policy,
      workspace: row.workspace ? { id: row.workspace.id, name: row.workspace.name } : null,
      what: row.what.kind === 'login'
        ? {
            kind: 'login',
            allowedOrigins: [...row.what.allowedOrigins],
            username: row.what.username,
            totp: row.what.totp
          }
        : row.what.kind === 'api_key'
          ? {
              kind: 'api_key',
              allowedHosts: [...row.what.allowedHosts],
              header: row.what.header,
              scheme: row.what.scheme
            }
          : { kind: 'env_bundle', keys: [...row.what.keys] },
      lastUsed: row.lastUsed ? { at: row.lastUsed.at, target: row.lastUsed.target } : null,
      kept: row.kept,
      pending: row.pending === null
        ? null
        : row.pending.kind === 'login'
          ? { kind: 'login', password: row.pending.password, totpSecret: row.pending.totpSecret }
          : row.pending.kind === 'api_key'
            ? { kind: 'api_key', token: row.pending.token }
            : { kind: 'env_bundle', values: Object.fromEntries(Object.entries(row.pending.values)) }
    }
  })
  return JSON.stringify({ v: 1, rows })
}
