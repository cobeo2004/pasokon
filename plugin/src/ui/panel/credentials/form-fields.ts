// The credential form's fields, by kind: what opening it puts in them, what they tell the model, and
// the changed secrets, which are read from their inputs only as a draft is written.

import type { Credential, CredentialKind, DraftFields, SecretFields, Snapshot } from '../../../protocol.ts'
import { el, setText } from '../../view/elements/el.ts'
import { createChoice, type Option } from './choice.ts'
import { scopeChoices, type CredentialForm, type FieldKey, type FormErrors } from './form-model.ts'
import type { createSecretFields } from './secret-field.ts'
import { createSettingsRows } from './settings-rows.ts'
import { createTextField } from './text-field.ts'
import { totpForm, withoutSpaces } from './totp.ts'
import { KINDS } from './words.ts'

const POLICIES: Option[] = [
  ['ask_per_session', 'Ask me once per session'],
  ['auto_allow_workspace', 'Always allow in its workspace', 'Agents use it without asking you.']
]

export function createFormFields(
  secrets: ReturnType<typeof createSecretFields>,
  /** Reads one saved field of the credential being edited, or null. */
  reveal: (pick: (fields: SecretFields) => unknown) => Promise<string | null>
) {
  let editing = false
  let kind: CredentialKind = 'login'

  const kinds = createChoice('pk-cred-kind', 'Kind', (value) => {
    password.open(false)
    totp.open(false)
    token.open(false)
    rows.clearSecrets()
    only(value as CredentialKind)
  })
  const kindLine = el('p', { class: 'pk-cred-kind' })
  const name = createTextField({ id: 'pk-cred-name', label: 'Name' })
  const scope = createChoice('pk-cred-scope', 'Where agents can use it', () => asking())
  const addresses = createTextField({ id: 'pk-cred-addresses', label: 'Addresses', rows: 3, hint: 'One per line, such as https://staging.example.com.' })
  const username = createTextField({ id: 'pk-cred-username', label: 'Username' })
  const password = secrets.field({
    id: 'pk-cred-password',
    label: 'Password',
    what: () => 'password',
    reveal: () => reveal((fields) => (fields.kind === 'login' ? fields.password : null))
  })
  const totp = secrets.field({
    id: 'pk-cred-totp',
    label: 'Authenticator secret',
    what: () => 'authenticator secret',
    hint: 'Optional. For sites that ask for a six-digit code.',
    removable: true,
    stored: withoutSpaces,
    reveal: () => reveal((fields) => (fields.kind === 'login' ? fields.totpSecret : null))
  })
  const hosts = createTextField({ id: 'pk-cred-hosts', label: 'Hosts', rows: 3, hint: 'One per line, such as api.example.com. Always over https.' })
  const header = createTextField({ id: 'pk-cred-header', label: 'Header' })
  const scheme = createTextField({ id: 'pk-cred-scheme', label: 'Before the key', hint: 'Can be empty.' })
  const token = secrets.field({
    id: 'pk-cred-token',
    label: 'Key',
    what: () => 'key',
    reveal: () => reveal((fields) => (fields.kind === 'api_key' ? fields.token : null))
  })
  const rows = createSettingsRows(secrets, (setting) =>
    reveal((fields) => (fields.kind === 'env_bundle' && Object.hasOwn(fields.values, setting) ? fields.values[setting] : null))
  )
  const notes = createTextField({ id: 'pk-cred-notes', label: 'Notes for the agent', rows: 3, prose: true, hint: "The agent reads this. Don't put a password here." })
  const policy = createChoice('pk-cred-policy', 'When an agent wants to use it')
  const alwaysAsk = el('p', { class: 'pk-muted pk-cred-always-ask' }, 'Credentials for all workspaces always ask you.')

  const login = el('div', { class: 'pk-fields' }, addresses.element, username.element, password.element, totp.element)
  const apiKey = el('div', { class: 'pk-fields' }, hosts.element, header.element, scheme.element, token.element)
  const element = el(
    'div',
    { class: 'pk-fields' },
    ...[kinds.element, kindLine, name.element, scope.element, login, apiKey, rows.element, notes.element, policy.element, alwaysAsk]
  )
  const plain = [name, addresses, username, hosts, header, scheme, notes]

  function only(next: CredentialKind): void {
    kind = next
    login.hidden = kind !== 'login'
    apiKey.hidden = kind !== 'api_key'
    rows.element.hidden = kind !== 'env_bundle'
  }

  /** A credential for all workspaces always asks. */
  function asking(): void {
    const all = scope.value === ''
    policy.offer('auto_allow_workspace', !all)
    if (all) policy.choose('ask_per_session')
    alwaysAsk.hidden = !all
  }

  function show(errors: FormErrors): void {
    for (const [field, message] of [
      [name, errors.name],
      [addresses, errors.addresses],
      [username, errors.username],
      [hosts, errors.hosts],
      [header, errors.header],
      [scheme, errors.scheme],
      [notes, errors.notes],
      [password, errors.password],
      [totp, errors.totp],
      [token, errors.token]
    ] as const) {
      field.wrong(message)
    }
    rows.wrong(errors.rows, errors.settings)
  }

  return {
    element,
    show,
    /** Fills it from the saved credential, or empties it for a new one. No secret is filled. */
    open(saved: Credential | null, focused: Snapshot['focused']): void {
      const what = saved?.what
      editing = saved !== null
      kinds.set(Object.entries(KINDS), what?.kind ?? 'login')
      kinds.element.hidden = editing
      kindLine.hidden = !editing
      setText(kindLine, what ? KINDS[what.kind] : '')
      name.set(saved?.name ?? '')
      notes.set(saved?.notes ?? '')
      const choices = scopeChoices(focused, saved).map((choice): Option => [choice.id ?? '', choice.label])
      scope.set(choices, saved ? (saved.workspace?.id ?? '') : choices[0]![0])
      policy.set(POLICIES, saved?.policy ?? 'ask_per_session')
      asking()
      addresses.set(what?.kind === 'login' ? what.allowedOrigins.join('\n') : '')
      username.set(what?.kind === 'login' ? what.username : '')
      password.open(what?.kind === 'login')
      totp.open(what?.kind === 'login' && what.totp)
      hosts.set(what?.kind === 'api_key' ? what.allowedHosts.join('\n') : '')
      header.set(what?.kind === 'api_key' ? what.header : 'Authorization')
      scheme.set(what?.kind === 'api_key' ? what.scheme : 'Bearer')
      token.open(what?.kind === 'api_key')
      rows.open(what?.kind === 'env_bundle' ? what.keys : editing ? [] : null)
      only(what?.kind ?? 'login')
      show({})
    },
    values: (): CredentialForm => ({
      editing,
      kind,
      name: name.value,
      notes: notes.value,
      workspaceId: scope.value || null,
      policy: policy.value as Credential['policy'],
      addresses: addresses.value,
      username: username.value,
      password: password.state(),
      totp: { ...totp.state(), form: totpForm(totp.typed()) },
      hosts: hosts.value,
      header: header.value,
      scheme: scheme.value,
      token: token.state(),
      settings: rows.values()
    }),
    /** The changed secrets alone, or null when none is changed. */
    changed(): DraftFields | null {
      if (kind === 'api_key') return token.typed() === '' ? null : { kind, token: token.typed() }
      if (kind === 'env_bundle') {
        const values = rows.typed()
        // `fromEntries`, so that a setting named `__proto__` is a setting like any other.
        return values.length ? { kind, values: Object.fromEntries(values) } : null
      }
      const fields: DraftFields = {
        kind,
        ...(password.typed() !== '' && { password: password.typed() }),
        ...(totp.removed ? { totpSecret: null } : totp.typed() !== '' && { totpSecret: totp.typed() })
      }
      return Object.keys(fields).length > 1 ? fields : null
    },
    focus(key: FieldKey): void {
      const fields = { name, addresses, username, hosts, header, scheme, notes }
      if (key === 'password') return password.focus()
      if (key === 'totp') return totp.focus()
      if (key === 'token') return token.focus()
      if (key in fields) return fields[key as keyof typeof fields].input.focus()
      rows.focus(key as 'add' | `name-${number}`)
    },
    /** `shut`: the store gives no saved value for now. */
    off(lost: boolean, busy: boolean, shut: boolean): void {
      for (const field of plain) field.readOnly(busy)
      for (const field of [password, totp, token]) field.off(lost, busy, shut)
      for (const group of [kinds, scope, policy]) group.off(busy)
      rows.off(lost, busy, shut)
    }
  }
}
