// A good credential form of each kind, for a test to spoil. Every value here is made up.

import { formErrors, NO_SECRET, type CredentialForm, type FormErrors } from '../panel/credentials/form-model.ts'

export const HAS = { has: true, bytes: 16 }

export const form = (over: Partial<CredentialForm> = {}): CredentialForm => ({
  editing: false,
  kind: 'login',
  name: 'Staging login',
  notes: '',
  workspaceId: 'ws-docs',
  policy: 'ask_per_session',
  addresses: 'https://staging.example.com',
  username: 'made-up-user',
  password: HAS,
  totp: { ...NO_SECRET, form: 'right' },
  hosts: 'api.example.com',
  header: 'Authorization',
  scheme: 'Bearer',
  token: HAS,
  settings: [{ name: 'API_URL', value: HAS }],
  ...over
})
export const errors = (over: Partial<CredentialForm>) => formErrors(form(over))
export const one = (over: Partial<CredentialForm>, field: keyof FormErrors) => errors(over)[field] ?? null

/** A test setting's row. */
export const row = (name: string, value = HAS, saved = false) => ({ name, value: { ...value, saved } })
