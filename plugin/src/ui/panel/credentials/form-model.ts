// What is wrong with the credential form, by the contract's rules, and what it asks to save. Pure. It
// is told whether a secret field holds something, how long that is and, for the authenticator secret,
// whether its form is right: never the value. No message quotes anything typed.

import { VAULT_LIMITS, type Credential, type CredentialDraft, type CredentialKind, type Snapshot } from '../../../protocol.ts'
import type { TotpForm } from './totp.ts'
import { ALL_WORKSPACES } from './words.ts'

/**
 * `bytes`: the UTF-8 bytes it takes in the stored JSON text, quotes and escapes counted.
 * `saved`: it reads Saved, so left alone the saved one stays.
 */
export type Secret = { has: boolean; bytes: number; saved?: boolean }
export const NO_SECRET: Secret = { has: false, bytes: 0 }
export type Setting = { name: string; value: Secret }

export type CredentialForm = {
  /** A saved credential is being changed; otherwise it is a first save. */
  editing: boolean
  kind: CredentialKind
  name: string
  notes: string
  workspaceId: string | null
  policy: Credential['policy']
  addresses: string
  username: string
  password: Secret
  totp: Secret & { form: TotpForm }
  hosts: string
  header: string
  scheme: string
  token: Secret
  settings: Setting[]
}

type Plain = 'name' | 'notes' | 'addresses' | 'username' | 'hosts' | 'header' | 'scheme' | 'password' | 'totp' | 'token'
export type FormErrors = Partial<Record<Plain | 'settings' | 'total', string>> & {
  /** By row, present when any row has something wrong. */
  rows?: { name?: string; value?: string }[]
}
/** A field by name, a setting's by its row, or the Add setting button. */
export type FieldKey = Plain | 'add' | `name-${number}` | `value-${number}`

const NAME = /^[A-Za-z0-9._-](?:[A-Za-z0-9._ -]*[A-Za-z0-9._-])?$/
const SETTING = /^[A-Za-z_][A-Za-z0-9_]*$/
const HEADER = /^[!#$%&'*+.^_`|~0-9A-Za-z-]+$/
const VISIBLE = /^[\x21-\x7e]*$/
/** Those the contract and the worker refuse, and with them every `Proxy-` header. */
const REFUSED_HEADERS = new Set(['host', 'content-length', 'transfer-encoding', 'connection', 'cookie', 'upgrade', 'te', 'trailer', 'expect', 'keep-alive'])
/** Space and control characters, which `URL` would drop or change without a word. */
const BROKEN = /[\s\u0000-\u001f\u007f-\u009f]/

const lines = (text: string) => text.split('\n').map((line) => line.trim())
const entries = (text: string) => lines(text).filter(Boolean)
const blank = ({ name, value }: Setting) => name.trim() === '' && !value.has && !value.saved

/** https, or http on this Mac, with no user name, path, query or wildcard. */
function isOrigin(line: string): boolean {
  if (line.length > VAULT_LIMITS.originChars || !/^https?:\/\//i.test(line) || BROKEN.test(line) || /[?#@\\*]/.test(line)) return false
  let url: URL
  try {
    url = new URL(line)
  } catch {
    return false
  }
  if (url.protocol === 'http:' && url.hostname !== 'localhost' && url.hostname !== '127.0.0.1') return false
  return url.pathname === '/' && !url.hostname.endsWith('.')
}

/** `host` or `host:port`: a name, not an address in numbers and not localhost. */
function isHost(line: string): boolean {
  if (line.length > VAULT_LIMITS.hostChars || BROKEN.test(line) || /[/?#@\\*[\]]/.test(line) || !/^[^:]+(:\d+)?$/.test(line)) return false
  let host: string
  try {
    // It writes every address in numbers as four of them, and throws for a port that is too high.
    host = new URL(`https://${line}`).hostname
  } catch {
    return false
  }
  return !/^\d+\.\d+\.\d+\.\d+$/.test(host) && !/(^|\.)localhost$/.test(host) && !host.endsWith('.')
}

/** A wrong line is named by its number as the person counts them, empty ones too. */
function listError(text: string, good: (line: string) => boolean, limit: number, none: string, wrong: string): string | undefined {
  const all = lines(text)
  const bad = all.findIndex((line) => line !== '' && !good(line))
  if (bad >= 0) return `${all.length === 1 ? 'That' : `Line ${bad + 1}`} ${wrong}`
  const count = entries(text).length
  if (count === 0) return none
  return count > limit ? `Use at most ${limit}.` : undefined
}

function nameError(text: string): string | undefined {
  const name = text.trim()
  if (!name) return 'Give it a name.'
  if (name.length > VAULT_LIMITS.nameChars) return `Use at most ${VAULT_LIMITS.nameChars} characters.`
  return NAME.test(name) ? undefined : 'Use letters, numbers, spaces, dots, dashes and underscores.'
}

function headerError(text: string): string | undefined {
  const header = text.trim()
  if (header.length > VAULT_LIMITS.headerChars || !HEADER.test(header)) return 'Enter a header name, such as Authorization.'
  const lower = header.toLowerCase()
  return REFUSED_HEADERS.has(lower) || lower.startsWith('proxy-') ? "That header can't be used." : undefined
}

function settingErrors(errors: FormErrors, form: CredentialForm): void {
  // A new one begins with a blank row, which counts for nothing.
  const skip = (row: Setting) => !form.editing && blank(row)
  const count = form.settings.filter((row) => !skip(row)).length
  if (count === 0) errors.settings = 'Add at least one setting.'
  else if (count > VAULT_LIMITS.settings) errors.settings = `Use at most ${VAULT_LIMITS.settings}.`
  const seen = new Set<string>()
  const rows = form.settings.map((row) => {
    const found: { name?: string; value?: string } = {}
    if (skip(row)) return found
    const name = row.name.trim()
    if (!SETTING.test(name) || name.length > VAULT_LIMITS.settingNameChars || seen.has(name)) {
      found.name = 'Use letters, numbers and underscores, and each name once.'
    }
    seen.add(name)
    if (!row.value.has && !row.value.saved) found.value = 'Enter a value.'
    return found
  })
  if (rows.some((row) => row.name || row.value)) errors.rows = rows
}

/** The secret fields the kind has, in the order they are on the page. */
function secretsOf(form: CredentialForm): [FieldKey, Secret][] {
  if (form.kind === 'login') return [['password', form.password], ['totp', form.totp]]
  if (form.kind === 'api_key') return [['token', form.token]]
  return form.settings.map((row, i) => [`value-${i}`, row.value])
}

/**
 * The bytes of the JSON text of the secret fields, which is what the worker counts. Only what was
 * typed is known here, so beside a saved value this is the least it can be.
 */
function storedBytes(form: CredentialForm): number {
  const typed = secretsOf(form).filter(([, secret]) => secret.has)
  // The text with an empty string for each typed value. It is ASCII when the names are right.
  const shape =
    form.kind === 'login'
      ? { kind: form.kind, password: form.password.has ? '' : undefined, totpSecret: form.totp.has ? '' : null }
      : form.kind === 'api_key'
        ? { kind: form.kind, token: form.token.has ? '' : undefined }
        : { kind: form.kind, values: Object.fromEntries(form.settings.filter((row) => row.value.has).map((row) => [row.name.trim(), ''])) }
  return JSON.stringify(shape).length + typed.reduce((sum, [, secret]) => sum + secret.bytes - '""'.length, 0)
}

export function formErrors(form: CredentialForm): FormErrors {
  const errors: FormErrors = {}
  const set = (field: Plain, message: string | undefined) => void (message && (errors[field] = message))
  set('name', nameError(form.name))
  if (form.notes.length > VAULT_LIMITS.notesChars) errors.notes = 'Use at most 1,000 characters.'
  if (form.kind === 'login') {
    const address = "isn't an address like https://example.com. http:// works only for localhost."
    set('addresses', listError(form.addresses, isOrigin, VAULT_LIMITS.origins, 'Enter at least one address.', address))
    if (form.username.length > VAULT_LIMITS.usernameChars) errors.username = `Use at most ${VAULT_LIMITS.usernameChars} characters.`
    if (!form.editing && !form.password.has) errors.password = 'Enter the password.'
    if (form.totp.has && form.totp.form === 'otpauth') errors.totp = 'Enter only the secret, not the whole otpauth address.'
    if (form.totp.has && form.totp.form === 'wrong') errors.totp = "That isn't an authenticator secret."
  } else if (form.kind === 'api_key') {
    set('hosts', listError(form.hosts, isHost, VAULT_LIMITS.hosts, 'Enter at least one host.', "isn't a host like api.example.com."))
    set('header', headerError(form.header))
    const scheme = form.scheme.trim()
    if (scheme.length > VAULT_LIMITS.schemeChars || !VISIBLE.test(scheme)) errors.scheme = 'Use at most 32 plain characters.'
    if (!form.editing && !form.token.has) errors.token = 'Enter the key.'
  } else {
    settingErrors(errors, form)
  }
  if (storedBytes(form) > VAULT_LIMITS.secretBytes) errors.total = 'That is too much to store in one credential.'
  return errors
}

/** The first wrong field down the page, which gets the focus; null when nothing is wrong. */
export function firstBad(errors: FormErrors, form: CredentialForm): FieldKey | null {
  const order: Record<CredentialKind, Plain[]> = {
    login: ['name', 'addresses', 'username', 'password', 'totp'],
    api_key: ['name', 'hosts', 'header', 'scheme', 'token'],
    env_bundle: ['name']
  }
  const plain = order[form.kind].find((field) => errors[field])
  if (plain) return plain
  if (form.kind === 'env_bundle') {
    const counted = form.settings.flatMap((row, i) => (!form.editing && blank(row) ? [] : [i]))
    const tooMany = counted[VAULT_LIMITS.settings]
    for (let i = 0; i < form.settings.length; i++) {
      if (i === tooMany || errors.rows?.[i]?.name) return `name-${i}`
      if (errors.rows?.[i]?.value) return `value-${i}`
    }
    if (errors.settings) return 'add'
  }
  if (errors.notes) return 'notes'
  return errors.total ? (secretsOf(form).find(([, secret]) => secret.has)?.[0] ?? null) : null
}

/** Where agents can use it: this workspace, the saved one if it is another, then all of them. */
export function scopeChoices(focused: Snapshot['focused'], saved: Credential | null): { id: string | null; label: string }[] {
  const here = focused?.local ? focused : null
  const other = saved?.workspace && saved.workspace.id !== here?.id ? saved.workspace : null
  return [
    ...(here ? [{ id: here.id, label: `This workspace (${here.name})` }] : []),
    ...(other ? [{ id: other.id, label: other.name }] : []),
    { id: null, label: ALL_WORKSPACES }
  ]
}

/** What a save asks for, without its secrets. */
export function credentialDraft(form: CredentialForm): CredentialDraft {
  const what: Credential['what'] =
    form.kind === 'login'
      ? {
          kind: 'login',
          allowedOrigins: entries(form.addresses),
          username: form.username,
          totp: form.totp.has || form.totp.saved === true
        }
      : form.kind === 'api_key'
        ? { kind: 'api_key', allowedHosts: entries(form.hosts), header: form.header.trim(), scheme: form.scheme.trim() }
        : { kind: 'env_bundle', keys: form.settings.filter((row) => !blank(row)).map((row) => row.name.trim()) }
  return {
    name: form.name.trim(),
    notes: form.notes,
    // A credential for all workspaces always asks.
    policy: form.workspaceId === null ? 'ask_per_session' : form.policy,
    workspaceId: form.workspaceId,
    what
  }
}
