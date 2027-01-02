// The page's side of `orca.secrets` for saved logins and keys: Show reads one saved field, and a
// save leaves its changed secrets in a draft for the worker. Nothing read or written is kept here.

import { CREDENTIAL_SECRET_PREFIX, DRAFT_SECRETS, DRAFT_STALE_MS, type DraftFields, type SecretFields, type StoredDraft } from '../../../protocol.ts'
import type { Bridge } from './bridge.ts'

export type VaultSecrets = ReturnType<typeof createVaultSecrets>

const isObject = (value: unknown): value is Record<string, unknown> => typeof value === 'object' && value !== null

/** What a key holds, or null. A parse error would quote the text, so none is let out. */
function parsed(text: string | null): unknown {
  try {
    return text === null ? null : JSON.parse(text)
  } catch {
    return null
  }
}

function draftIn(text: string | null): StoredDraft | null {
  const held = parsed(text)
  if (!isObject(held) || held.v !== 1 || typeof held.id !== 'string' || !Number.isFinite(held.at) || !isObject(held.fields)) return null
  return held as StoredDraft
}

export function createVaultSecrets(
  { readSecret, writeSecret, deleteSecret }: Pick<Bridge, 'readSecret' | 'writeSecret' | 'deleteSecret'>,
  /** The time of day: a draft's age is read by other pages and by the worker. */
  now: () => number,
  random: (bytes: Uint8Array<ArrayBuffer>) => void
) {
  function newId(): string {
    const bytes = new Uint8Array(16)
    random(bytes)
    return [...bytes].map((byte) => byte.toString(16).padStart(2, '0')).join('')
  }

  /** Empty, not a draft, old enough, or dated further ahead than any clock should be. */
  function free(text: string | null): boolean {
    const draft = draftIn(text)
    return !draft || Math.abs(now() - draft.at) > DRAFT_STALE_MS
  }

  /** Deletes the draft from the key that still holds this id. Never throws. */
  async function dropDraft(id: string): Promise<void> {
    await Promise.all(
      DRAFT_SECRETS.map(async (key) => {
        try {
          if (draftIn(await readSecret(key))?.id === id) await deleteSecret(key)
        } catch {
          // The worker empties every draft as it starts.
        }
      })
    )
  }

  return {
    dropDraft,

    /** The one string `pick` takes from a saved credential, or null when there is none to show. */
    async reveal(credentialId: string, pick: (fields: SecretFields) => unknown): Promise<string | null> {
      const held = parsed(await readSecret(CREDENTIAL_SECRET_PREFIX + credentialId))
      if (!isObject(held) || held.v !== 1 || !isObject(held.fields)) return null
      try {
        const value = pick(held.fields as SecretFields)
        return typeof value === 'string' ? value : null
      } catch {
        return null
      }
    },

    /**
     * Writes these changed secrets to a free draft key and answers the draft's id, or null when
     * there is no room. Rejects when the store fails, after trying to take out what was written.
     */
    async putDraft(fields: DraftFields): Promise<string | null> {
      const id = newId()
      try {
        // Two windows can pick the same key, so what was written is read back, and tried once more.
        for (let tries = 0; tries < 2; tries++) {
          const held = await Promise.all(DRAFT_SECRETS.map(readSecret))
          const key = DRAFT_SECRETS[held.findIndex(free)]
          if (!key) return null
          await writeSecret(key, JSON.stringify({ v: 1, id, at: now(), fields } satisfies StoredDraft), () => void dropDraft(id))
          if (draftIn(await readSecret(key))?.id === id) return id
        }
        return null
      } catch (error) {
        void dropDraft(id)
        throw error
      }
    }
  }
}
