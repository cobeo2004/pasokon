// Credentials as the worker lists them, for tests. Every value here is made up.

import type { Credential } from '../../protocol.ts'

/** A login of the workspace `docs`, never used. */
export function credential(over: Partial<Credential> = {}): Credential {
  return {
    id: 'c1',
    name: 'Staging login',
    notes: '',
    workspace: { id: 'ws-docs', name: 'docs' },
    policy: 'ask_per_session',
    lastUsed: null,
    what: { kind: 'login', allowedOrigins: ['https://staging.example.com'], username: 'made-up-user', totp: false },
    ...over
  }
}

export const keyCredential = (over: Partial<Credential> = {}): Credential =>
  credential({
    id: 'c2',
    name: 'Payments key',
    what: { kind: 'api_key', allowedHosts: ['api.example.com', 'api.example.com:8443'], header: 'Authorization', scheme: 'Bearer' },
    ...over
  })

export const envCredential = (over: Partial<Credential> = {}): Credential =>
  credential({ id: 'c3', name: 'Test env', what: { kind: 'env_bundle', keys: ['API_URL', 'API_TOKEN', 'DB_NAME'] }, ...over })
