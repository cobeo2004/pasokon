// Shared test data for the vault tests.

import type { CredentialDraft, SecretFields } from '../../vault-protocol.ts'
import type { SavedRow } from './index-format.ts'

export const ID_A = 'a'.repeat(32)
export const ID_B = 'b'.repeat(32)
export const DRAFT_ID = 'c'.repeat(32)
export const OTHER_ID = 'd'.repeat(32)

export const loginDraft = (over: Partial<CredentialDraft> = {}): CredentialDraft => ({
  name: 'Staging',
  notes: '',
  policy: 'ask_per_session',
  workspaceId: null,
  what: {
    kind: 'login',
    allowedOrigins: ['https://example.com'],
    username: 'person',
    totp: false
  },
  ...over
})

export const apiDraft = (over: Partial<CredentialDraft> = {}): CredentialDraft => ({
  name: 'Api',
  notes: '',
  policy: 'ask_per_session',
  workspaceId: null,
  what: {
    kind: 'api_key',
    allowedHosts: ['api.example.com'],
    header: 'Authorization',
    scheme: 'Bearer'
  },
  ...over
})

export const envDraft = (over: Partial<CredentialDraft> = {}): CredentialDraft => ({
  name: 'Settings',
  notes: '',
  policy: 'ask_per_session',
  workspaceId: null,
  what: { kind: 'env_bundle', keys: ['TOKEN', 'OTHER'] },
  ...over
})

export const draftJson = (id: string, fields: unknown, at = 1_000): string =>
  JSON.stringify({ v: 1, id, at, fields })

export const secretJson = (fields: SecretFields): string => JSON.stringify({ v: 1, fields })

export const loginFields = (password = 'hunter2', totpSecret: string | null = null): SecretFields => ({
  kind: 'login',
  password,
  totpSecret
})

export const apiFields = (token = 'api-token'): SecretFields => ({ kind: 'api_key', token })

export const envFields = (values: Record<string, string>): SecretFields => ({
  kind: 'env_bundle',
  values
})

export const savedRowJson = ({
  id = ID_A,
  version = 1,
  name = 'Staging',
  workspace = null,
  kept = false,
  pending = null,
  what,
  bytes,
  lastUsed = null
}: {
  id?: string
  version?: number
  name?: string
  workspace?: { id: string; name: string } | null
  kept?: boolean
  pending?: SecretFields | null
  what: CredentialDraft['what']
  bytes?: number
  lastUsed?: { at: number; target: string } | null
}): SavedRow => ({
  state: 'saved',
  id,
  version,
  bytes: bytes ?? 80,
  name,
  notes: '',
  policy: 'ask_per_session',
  workspace,
  what,
  lastUsed,
  kept,
  pending
})

export const indexJson = (rows: unknown[]): string => JSON.stringify({ v: 1, rows })
