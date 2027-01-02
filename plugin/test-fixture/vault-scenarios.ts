// Scenarios with saved logins and keys: the Snapshot of each, and what its store holds. Every
// secret here is made up and says so.

import type { Credential, SecretFields, Snapshot, Vault } from '../src/protocol.ts'
import { NOW, SCENARIOS } from './scenarios.ts'

export type Saved = { credential: Credential; fields: SecretFields }

const MINUTE = 60_000
const DOCS = { id: 'ws-docs', name: 'docs' }
const APP = { id: 'ws-app', name: 'app' }

const id = (n: number) => n.toString(16).padStart(32, '0')

export function shown(state: Vault['state'], focused = DOCS): Snapshot {
  return {
    ...SCENARIOS['agent-working'],
    focused: { ...focused, local: true },
    vault: { state, rev: 1, approvals: [], grants: 0, leftOver: [] }
  }
}

type Common = Partial<Omit<Credential, 'id' | 'name' | 'what'>>

const credential = (n: number, name: string, what: Credential['what'], over: Common): Credential => ({
  id: id(n),
  name,
  notes: '',
  workspace: null,
  policy: 'ask_per_session',
  lastUsed: null,
  ...over,
  what
})

export function login(n: number, name: string, origins: string[], over: Common = {}, authenticator = false): Saved {
  const what = { kind: 'login' as const, allowedOrigins: origins, username: 'tester@example.com', totp: authenticator }
  const totpSecret = authenticator ? 'MADEUPABCDEFGH234567' : null
  return { credential: credential(n, name, what, over), fields: { kind: 'login', password: `made-up-password-${n}`, totpSecret } }
}

function apiKey(n: number, name: string, hosts: string[], over: Common = {}): Saved {
  const what = { kind: 'api_key' as const, allowedHosts: hosts, header: 'Authorization', scheme: 'Bearer' }
  return { credential: credential(n, name, what, over), fields: { kind: 'api_key', token: `made-up-token-${n}` } }
}

function settings(n: number, name: string, keys: string[], over: Common = {}): Saved {
  const values = Object.fromEntries(keys.map((key) => [key, `made-up-value-${n}-of-${key.toLowerCase()}`]))
  return { credential: credential(n, name, { kind: 'env_bundle', keys }, over), fields: { kind: 'env_bundle', values } }
}

export const some = [
  login(
    1,
    'Staging login',
    ['https://staging.example.com', 'https://admin.example.com', 'http://localhost:3000'],
    {
      workspace: DOCS,
      notes: 'The test account. It can change nothing that matters.',
      lastUsed: { at: NOW - 18 * MINUTE, target: 'https://staging.example.com' }
    },
    true
  ),
  apiKey(2, 'Payments test key', ['api.example.com']),
  settings(3, 'Local settings', ['DATABASE_URL', 'API_SECRET', 'SMTP_PASSWORD'], {
    workspace: APP,
    policy: 'auto_allow_workspace',
    lastUsed: { at: NOW - 24 * 60 * MINUTE, target: 'npm test' }
  })
]

const MARKED_DOCS = { id: DOCS.id, name: '<i>docs</i>' }

const markup = [
  login(1, 'Marked login', ['https://<b>staging</b>.example.com'], {
    workspace: MARKED_DOCS,
    notes: '<img src=x onerror=alert(1)> <script>alert(2)</script>',
    lastUsed: { at: NOW - MINUTE, target: '<u>https://staging.example.com</u>' }
  }),
  apiKey(2, 'Marked key', ['<b>api</b>.example.com'], { workspace: { id: APP.id, name: '<b>app</b>' }, notes: '<b>bold</b>' })
]

const many = Array.from({ length: 200 }, (_, i) => {
  const n = i + 1
  const name = `Saved ${String(n).padStart(3, '0')}`
  const over = { workspace: [DOCS, null, APP][i % 3]! }
  if (i % 3 === 1) return apiKey(n, name, [`api${n}.example.com`], over)
  if (i % 3 === 2) return settings(n, name, ['DATABASE_URL'], over)
  return login(n, name, [`https://site${n}.example.com`], over)
})

export const VAULT_SCENARIOS = {
  'vault-empty': shown('ok'),
  'vault-some': shown('ok'),
  'vault-starting': shown('starting'),
  'vault-unavailable': shown('unavailable'),
  'vault-markup': shown('ok', MARKED_DOCS),
  'vault-many': shown('ok')
}

export const VAULT_SAVED: Record<keyof typeof VAULT_SCENARIOS, Saved[]> = {
  'vault-empty': [],
  'vault-some': some,
  // The list a store that is still starting comes to hold.
  'vault-starting': some,
  'vault-unavailable': [],
  'vault-markup': markup,
  'vault-many': many
}

export const VAULT_NAMES = Object.keys(VAULT_SCENARIOS) as (keyof typeof VAULT_SCENARIOS)[]
