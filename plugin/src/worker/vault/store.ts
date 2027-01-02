// The calls to orca.secrets for the index, the credential secrets and the drafts, each through within.

import type { OrcaWorkerApi } from 'orca/worker'
import { CREDENTIAL_SECRET_PREFIX, DRAFT_SECRETS } from '../../vault-protocol.ts'
import type { Clock } from '../deps.ts'
import { within } from '../within.ts'
import { INDEX_KEY } from './index-format.ts'

export type Protection = 'ok' | 'unavailable' | 'failed'

export type VaultStore = {
  protection(): Promise<Protection>
  getIndex(): Promise<string | null>
  setIndex(text: string): Promise<void>
  getSecret(id: string): Promise<string | null>
  setSecret(id: string, text: string): Promise<void>
  deleteSecret(id: string): Promise<void>
  getDraft(key: string): Promise<string | null>
  deleteDraft(key: string): Promise<void>
}

export const DRAFT_KEYS = DRAFT_SECRETS

export function createVaultStore(orca: OrcaWorkerApi, clock: Clock): VaultStore {
  const read = (key: string): Promise<string | null> =>
    within(clock, async () => {
      const value = await orca.secrets.get(key)
      return typeof value === 'string' ? value : null
    })

  const write = (key: string, value: string): Promise<void> =>
    within(clock, async () => {
      await orca.secrets.set(key, value)
    })

  const remove = (key: string): Promise<void> =>
    within(clock, async () => {
      await orca.secrets.delete(key)
    })

  async function protection(): Promise<Protection> {
    let answer: { status?: unknown }
    try {
      answer = await within(clock, () => orca.host.call('secrets.protection'))
    } catch {
      return 'failed'
    }
    return answer.status === 'os-keyring' ? 'ok' : 'unavailable'
  }

  return {
    protection,
    getIndex: () => read(INDEX_KEY),
    setIndex: (text) => write(INDEX_KEY, text),
    getSecret: (id) => read(CREDENTIAL_SECRET_PREFIX + id),
    setSecret: (id, text) => write(CREDENTIAL_SECRET_PREFIX + id, text),
    deleteSecret: (id) => remove(CREDENTIAL_SECRET_PREFIX + id),
    getDraft: (key) => read(key),
    deleteDraft: (key) => remove(key)
  }
}
