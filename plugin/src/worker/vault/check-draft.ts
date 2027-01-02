// Checks a CredentialDraft and returns it in its saved form, or a Failure.

import type { Failure } from '../../protocol.ts'
import type { CredentialDraft } from '../../vault-protocol.ts'
import { VAULT_LIMITS } from '../../vault-protocol.ts'
import { hasControl, isVisibleAscii, normalizeHeader, normalizeHost, normalizeOrigin } from './addresses.ts'

export type DraftResult =
  | { ok: true; draft: CredentialDraft }
  | { ok: false; error: Failure }

const DRAFT_KEYS = ['name', 'notes', 'policy', 'workspaceId', 'what'] as const
const LOGIN_KEYS = ['kind', 'allowedOrigins', 'username', 'totp'] as const
const API_KEY_KEYS = ['kind', 'allowedHosts', 'header', 'scheme'] as const
const ENV_KEYS = ['kind', 'keys'] as const
const SETTING_NAME = /^[A-Za-z_][A-Za-z0-9_]*$/
const NOTES_CONTROL = /[\u0000-\u0008\u000B-\u001F\u007F-\u009F]/

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === 'object' && value !== null && !Array.isArray(value)

export const hasExactKeys = (value: Record<string, unknown>, keys: readonly string[]): boolean =>
  Object.keys(value).length === keys.length && keys.every((key) => Object.hasOwn(value, key))

const invalid = (field: string, sentence: string): DraftResult => ({
  ok: false,
  error: { code: 'invalid_input', message: `${field} ${sentence}` }
})

/** The same rule as `credential_ok` in the Rust project manifest. */
export function credentialNameOk(name: string): boolean {
  if (name.length < 1 || name.length > VAULT_LIMITS.nameChars) return false
  if (name.startsWith(' ') || name.endsWith(' ')) return false
  return /^[A-Za-z0-9._ -]+$/.test(name)
}

function checkName(value: unknown): string | DraftResult {
  if (typeof value !== 'string') return invalid('name', 'must be text.')
  if (!credentialNameOk(value)) {
    return invalid(
      'name',
      `must be 1 to ${VAULT_LIMITS.nameChars} characters of letters, digits, '.', '_', '-' and inner spaces.`
    )
  }
  return value
}

function checkNotes(value: unknown): string | DraftResult {
  if (typeof value !== 'string') return invalid('notes', 'must be text.')
  const notes = value.replace(/\r\n/g, '\n')
  if (NOTES_CONTROL.test(notes)) return invalid('notes', 'must have no control characters except line breaks and tabs.')
  if (notes.length > VAULT_LIMITS.notesChars) {
    return invalid('notes', `must be at most ${VAULT_LIMITS.notesChars} characters.`)
  }
  return notes
}

function checkOrigins(value: unknown): string[] | DraftResult {
  if (!Array.isArray(value)) return invalid('allowedOrigins', 'must be a list of origins.')
  if (value.length < 1 || value.length > VAULT_LIMITS.origins) {
    return invalid('allowedOrigins', `must have 1 to ${VAULT_LIMITS.origins} origins.`)
  }
  const saved: string[] = []
  const seen = new Set<string>()
  for (const item of value) {
    if (typeof item !== 'string' || item.length > VAULT_LIMITS.originChars) {
      return invalid(
        'allowedOrigins',
        `must hold https origins (or http on localhost or 127.0.0.1), each at most ${VAULT_LIMITS.originChars} characters.`
      )
    }
    const origin = normalizeOrigin(item)
    if (origin === null || origin.length > VAULT_LIMITS.originChars) {
      return invalid(
        'allowedOrigins',
        `must hold https origins (or http on localhost or 127.0.0.1), each at most ${VAULT_LIMITS.originChars} characters.`
      )
    }
    if (!seen.has(origin)) {
      seen.add(origin)
      saved.push(origin)
    }
  }
  return saved
}

function checkHosts(value: unknown): string[] | DraftResult {
  if (!Array.isArray(value)) return invalid('allowedHosts', 'must be a list of host names.')
  if (value.length < 1 || value.length > VAULT_LIMITS.hosts) {
    return invalid('allowedHosts', `must have 1 to ${VAULT_LIMITS.hosts} hosts.`)
  }
  const saved: string[] = []
  const seen = new Set<string>()
  for (const item of value) {
    if (typeof item !== 'string' || item.length > VAULT_LIMITS.hostChars) {
      return invalid(
        'allowedHosts',
        `must hold host names over https, each at most ${VAULT_LIMITS.hostChars} characters.`
      )
    }
    const host = normalizeHost(item)
    if (host === null || host.length > VAULT_LIMITS.hostChars) {
      return invalid(
        'allowedHosts',
        `must hold host names over https, each at most ${VAULT_LIMITS.hostChars} characters.`
      )
    }
    if (!seen.has(host)) {
      seen.add(host)
      saved.push(host)
    }
  }
  return saved
}

function checkSettingsKeys(value: unknown): string[] | DraftResult {
  if (!Array.isArray(value)) return invalid('keys', 'must be a list of setting names.')
  if (value.length < 1 || value.length > VAULT_LIMITS.settings) {
    return invalid('keys', `must have 1 to ${VAULT_LIMITS.settings} setting names.`)
  }
  const saved: string[] = []
  const seen = new Set<string>()
  for (const item of value) {
    if (
      typeof item !== 'string' ||
      item.length < 1 ||
      item.length > VAULT_LIMITS.settingNameChars ||
      !SETTING_NAME.test(item) ||
      seen.has(item)
    ) {
      return invalid(
        'keys',
        `must hold 1 to ${VAULT_LIMITS.settings} different setting names of at most ${VAULT_LIMITS.settingNameChars} characters.`
      )
    }
    seen.add(item)
    saved.push(item)
  }
  return saved
}

function checkWhat(value: unknown): CredentialDraft['what'] | DraftResult {
  if (!isRecord(value) || typeof value.kind !== 'string') {
    return invalid('what', 'must describe a login, an api_key or an env_bundle.')
  }
  if (value.kind === 'login') {
    if (!hasExactKeys(value, LOGIN_KEYS)) {
      return invalid('what', 'must have kind, allowedOrigins, username and totp for a login.')
    }
    const allowedOrigins = checkOrigins(value.allowedOrigins)
    if (!Array.isArray(allowedOrigins)) return allowedOrigins
    const { username, totp } = value
    if (typeof username !== 'string' || username.length > VAULT_LIMITS.usernameChars || hasControl(username)) {
      return invalid(
        'username',
        `must be at most ${VAULT_LIMITS.usernameChars} characters without control characters.`
      )
    }
    if (typeof totp !== 'boolean') return invalid('what.totp', 'must be true or false.')
    return { kind: 'login', allowedOrigins, username, totp: false }
  }
  if (value.kind === 'api_key') {
    if (!hasExactKeys(value, API_KEY_KEYS)) {
      return invalid('what', 'must have kind, allowedHosts, header and scheme for an api_key.')
    }
    const allowedHosts = checkHosts(value.allowedHosts)
    if (!Array.isArray(allowedHosts)) return allowedHosts
    const { header, scheme } = value
    if (typeof header !== 'string' || header.length < 1 || header.length > VAULT_LIMITS.headerChars) {
      return invalid(
        'header',
        `must be a header name of at most ${VAULT_LIMITS.headerChars} characters.`
      )
    }
    if (normalizeHeader(header) === null) {
      return invalid(
        'header',
        'must be an allowed header name; Host, Content-Length, Transfer-Encoding, Connection, Cookie, Upgrade, TE, Trailer, Expect, Keep-Alive and Proxy- header names are refused.'
      )
    }
    if (typeof scheme !== 'string' || scheme.length > VAULT_LIMITS.schemeChars || !isVisibleAscii(scheme)) {
      return invalid(
        'scheme',
        `must be at most ${VAULT_LIMITS.schemeChars} visible characters without spaces.`
      )
    }
    return { kind: 'api_key', allowedHosts, header, scheme }
  }
  if (value.kind === 'env_bundle') {
    if (!hasExactKeys(value, ENV_KEYS)) {
      return invalid('what', 'must have kind and keys for an env_bundle.')
    }
    const keys = checkSettingsKeys(value.keys)
    if (!Array.isArray(keys)) return keys
    return { kind: 'env_bundle', keys }
  }
  return invalid('what.kind', 'must be login, api_key or env_bundle.')
}

export function checkDraft(raw: unknown): DraftResult {
  if (!isRecord(raw) || !hasExactKeys(raw, DRAFT_KEYS)) {
    return invalid('draft', 'must have exactly name, notes, policy, workspaceId and what.')
  }
  const name = checkName(raw.name)
  if (typeof name !== 'string') return name
  const notes = checkNotes(raw.notes)
  if (typeof notes !== 'string') return notes
  const { policy, workspaceId } = raw
  if (typeof policy !== 'string' || (policy !== 'ask_per_session' && policy !== 'auto_allow_workspace')) {
    return invalid('policy', 'must be ask_per_session or auto_allow_workspace.')
  }
  if (workspaceId !== null && typeof workspaceId !== 'string') {
    return invalid('workspaceId', 'must be a workspace id or null.')
  }
  if (policy === 'auto_allow_workspace' && workspaceId === null) {
    return invalid('policy', 'auto_allow_workspace needs a workspace.')
  }
  const what = checkWhat(raw.what)
  if ('ok' in what) return what
  return { ok: true, draft: { name, notes, policy, workspaceId, what } }
}
