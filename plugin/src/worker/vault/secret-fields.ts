// Checks a draft's secret fields, merges them with the saved ones, and parses stored secrets and drafts.

import type { Failure } from '../../protocol.ts'
import type { DraftFields, SecretFields, StoredDraft } from '../../vault-protocol.ts'
import { VAULT_LIMITS } from '../../vault-protocol.ts'
import { utf8ByteLength } from './index-format.ts'
import { isHexId } from './index-format.ts'

export type MergeResult =
  | { ok: true; fields: SecretFields; changed: boolean }
  | { ok: false; error: Failure }

export type MergeInput = {
  kind: 'login' | 'api_key' | 'env_bundle'
  keys: string[]
  draft: DraftFields | null
  saved: SecretFields | null
}

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === 'object' && value !== null && !Array.isArray(value)

const hasExactKeys = (value: Record<string, unknown>, keys: readonly string[]): boolean =>
  Object.keys(value).length === keys.length && keys.every((key) => Object.hasOwn(value, key))

const hasOnlyKeys = (value: Record<string, unknown>, keys: readonly string[]): boolean =>
  Object.keys(value).every((key) => keys.includes(key))

const invalid = (field: string, sentence: string): Failure => ({
  code: 'invalid_input',
  message: `${field} ${sentence}`
})

export const validPassword = (value: string): boolean => value.length >= 1 && !value.includes('\u0000')
export const validSettingValue = (value: string): boolean =>
  value.length >= 1 && !value.includes('\u0000')
export const validToken = (value: string): boolean =>
  value.length >= 1 && /^[\x21-\x7E](?:[\x21-\x7E ]*[\x21-\x7E])?$/.test(value)
const validStoredTotp = (value: string): boolean => /^[A-Z2-7]{16,128}$/.test(value)

const checkTotp = (value: string): string | Failure => {
  if (value.slice(0, 8).toLowerCase() === 'otpauth:') {
    return {
      code: 'invalid_input',
      message: 'Paste the secret itself, not the otpauth:// address.'
    }
  }
  const cleaned = value.replace(/ /g, '').replace(/=+$/, '').toUpperCase()
  if (
    cleaned.length < VAULT_LIMITS.totpSecretMinChars ||
    cleaned.length > VAULT_LIMITS.totpSecretMaxChars ||
    !/^[A-Z2-7]+$/.test(cleaned)
  ) {
    return invalid(
      'totpSecret',
      `must be ${VAULT_LIMITS.totpSecretMinChars} to ${VAULT_LIMITS.totpSecretMaxChars} characters of A-Z and 2-7, in base32.`
    )
  }
  return cleaned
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

/** A saved secret that is missing, malformed or breaks the field rules counts as nothing saved. */
export function parseStoredSecret(text: string | null): SecretFields | null {
  if (text === null) return null
  let value: unknown
  try {
    value = JSON.parse(text)
  } catch {
    return null
  }
  if (!isRecord(value) || !hasExactKeys(value, ['v', 'fields']) || value.v !== 1) return null
  const fields = value.fields
  if (!isRecord(fields) || typeof fields.kind !== 'string') return null
  if (fields.kind === 'login') {
    if (!hasExactKeys(fields, ['kind', 'password', 'totpSecret'])) return null
    if (typeof fields.password !== 'string' || !validPassword(fields.password)) return null
    const totp = fields.totpSecret
    if (totp !== null && (typeof totp !== 'string' || !validStoredTotp(totp))) return null
    return { kind: 'login', password: fields.password, totpSecret: totp }
  }
  if (fields.kind === 'api_key') {
    if (!hasExactKeys(fields, ['kind', 'token'])) return null
    if (typeof fields.token !== 'string' || !validToken(fields.token)) return null
    return { kind: 'api_key', token: fields.token }
  }
  if (fields.kind === 'env_bundle') {
    if (!hasExactKeys(fields, ['kind', 'values'])) return null
    const values = parseValues(fields.values)
    if (values === null || !Object.values(values).every(validSettingValue)) return null
    return { kind: 'env_bundle', values }
  }
  return null
}

const parseDraftFields = (value: unknown): DraftFields | null => {
  if (!isRecord(value) || typeof value.kind !== 'string') return null
  if (value.kind === 'login') {
    if (!hasOnlyKeys(value, ['kind', 'password', 'totpSecret'])) return null
    if (Object.hasOwn(value, 'password') && typeof value.password !== 'string') return null
    const totp = value.totpSecret
    if (Object.hasOwn(value, 'totpSecret') && totp !== null && typeof totp !== 'string') return null
    return {
      kind: 'login',
      ...(Object.hasOwn(value, 'password') ? { password: value.password as string } : {}),
      ...(Object.hasOwn(value, 'totpSecret') ? { totpSecret: totp as string | null } : {})
    }
  }
  if (value.kind === 'api_key') {
    if (!hasOnlyKeys(value, ['kind', 'token'])) return null
    if (Object.hasOwn(value, 'token') && typeof value.token !== 'string') return null
    return { kind: 'api_key', ...(Object.hasOwn(value, 'token') ? { token: value.token as string } : {}) }
  }
  if (value.kind === 'env_bundle') {
    if (!hasExactKeys(value, ['kind', 'values'])) return null
    const values = parseValues(value.values)
    if (values === null) return null
    return { kind: 'env_bundle', values }
  }
  return null
}

/** A draft that doesn't parse is never a match for a save. */
export function parseDraft(text: unknown): StoredDraft | null {
  if (typeof text !== 'string') return null
  let value: unknown
  try {
    value = JSON.parse(text)
  } catch {
    return null
  }
  if (!isRecord(value) || !hasExactKeys(value, ['v', 'id', 'at', 'fields']) || value.v !== 1) return null
  if (!isHexId(value.id)) return null
  if (typeof value.at !== 'number' || !Number.isFinite(value.at)) return null
  const fields = parseDraftFields(value.fields)
  if (fields === null) return null
  return { v: 1, id: value.id, at: value.at, fields }
}

const sameFields = (left: SecretFields, right: SecretFields): boolean => {
  if (left.kind !== right.kind) return false
  if (left.kind === 'login' && right.kind === 'login') {
    return left.password === right.password && left.totpSecret === right.totpSecret
  }
  if (left.kind === 'api_key' && right.kind === 'api_key') return left.token === right.token
  if (left.kind === 'env_bundle' && right.kind === 'env_bundle') {
    const leftKeys = Object.keys(left.values)
    const rightKeys = Object.keys(right.values)
    if (leftKeys.length !== rightKeys.length) return false
    return leftKeys.every(
      (key) => Object.hasOwn(right.values, key) && left.values[key] === right.values[key]
    )
  }
  return false
}

/** The merged secret, or the first field refusal. */
export function mergeSecret({ kind, keys, draft, saved }: MergeInput): MergeResult {
  const current = saved !== null && saved.kind === kind ? saved : null
  if (draft !== null && draft.kind !== kind) {
    return { ok: false, error: invalid('fields.kind', 'must equal what.kind.') }
  }
  if (kind === 'login') {
    let password: string
    if (draft !== null && draft.kind === 'login' && Object.hasOwn(draft, 'password')) {
      password = draft.password as string
      if (!validPassword(password)) {
        return { ok: false, error: invalid('password', 'must be at least 1 character and contain no NUL.') }
      }
    } else if (current !== null && current.kind === 'login') {
      password = current.password
    } else {
      return { ok: false, error: invalid('password', 'is required and must be at least 1 character with no NUL.') }
    }
    let totpSecret: string | null = current !== null && current.kind === 'login' ? current.totpSecret : null
    if (draft !== null && draft.kind === 'login' && Object.hasOwn(draft, 'totpSecret')) {
      if (draft.totpSecret === null) {
        totpSecret = null
      } else if (typeof draft.totpSecret === 'string') {
        const checked = checkTotp(draft.totpSecret)
        if (typeof checked !== 'string') return { ok: false, error: checked }
        totpSecret = checked
      } else {
        return { ok: false, error: invalid('totpSecret', 'must be text or null.') }
      }
    }
    const fields: SecretFields = { kind: 'login', password, totpSecret }
    return { ok: true, fields, changed: current === null || !sameFields(current, fields) }
  }
  if (kind === 'api_key') {
    let token: string
    if (draft !== null && draft.kind === 'api_key' && Object.hasOwn(draft, 'token')) {
      token = draft.token as string
    } else if (current !== null && current.kind === 'api_key') {
      token = current.token
    } else {
      return { ok: false, error: invalid('token', 'is required and must be visible ASCII with inner spaces only.') }
    }
    if (!validToken(token)) {
      return { ok: false, error: invalid('token', 'must be visible ASCII with inner spaces only.') }
    }
    const fields: SecretFields = { kind: 'api_key', token }
    return { ok: true, fields, changed: current === null || !sameFields(current, fields) }
  }
  const savedValues: Record<string, string> =
    current !== null && current.kind === 'env_bundle' ? current.values : Object.fromEntries([])
  const draftValues = draft !== null && draft.kind === 'env_bundle' ? draft.values : null
  const allowed = new Set(keys)
  if (draftValues !== null) {
    for (const [name, value] of Object.entries(draftValues)) {
      if (!allowed.has(name) || !validSettingValue(value)) {
        return {
          ok: false,
          error: invalid('values', 'must give every setting in keys a value without NUL, and only names in keys.')
        }
      }
    }
  }
  const entries: [string, string][] = []
  for (const name of keys) {
    const value = draftValues !== null && Object.hasOwn(draftValues, name)
      ? draftValues[name]
      : Object.hasOwn(savedValues, name)
        ? savedValues[name]
        : undefined
    if (value === undefined || !validSettingValue(value)) {
      return {
        ok: false,
        error: invalid('values', 'must give every setting in keys a value without NUL, and only names in keys.')
      }
    }
    entries.push([name, value])
  }
  const fields: SecretFields = { kind: 'env_bundle', values: Object.fromEntries(entries) }
  return { ok: true, fields, changed: current === null || !sameFields(current, fields) }
}

export const storedSecretText = (fields: SecretFields): string => JSON.stringify({ v: 1, fields })
export const storedSecretBytes = (fields: SecretFields): number => utf8ByteLength(storedSecretText(fields))
export const secretFieldsBytes = (fields: SecretFields): number =>
  utf8ByteLength(JSON.stringify(fields))
