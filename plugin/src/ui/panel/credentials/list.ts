// The saved credentials as the view last had them. Only the latest answer counts.

import type { Credential } from '../../../protocol.ts'
import type { Surface } from '../../view/surface/surface.ts'
import { UNANSWERED } from '../../view/words.ts'

export function createCredentialList(surface: Surface, changed: (refused: string | null) => void) {
  let credentials: readonly Credential[] | null = null
  let refused: string | null = null
  let asked = 0

  /** The credentials, why they were not given, or null while the store is still starting. */
  async function read(): Promise<readonly Credential[] | string | null> {
    const answer = await surface.request('credential.list').catch(() => null)
    if (!answer) return UNANSWERED
    if (answer.ok) return answer.value.credentials
    // That is Loading…, not a refusal, and it is asked for again once the store has started.
    if (answer.error.code === 'not_ready' && surface.store.snapshot?.vault?.state === 'starting') return null
    return answer.error.message
  }

  return {
    get credentials() {
      return credentials
    },
    /** Why the latest one was not given. The list before it stays. */
    get refused() {
      return refused
    },
    async ask(): Promise<void> {
      const mine = ++asked
      const answer = await read()
      if (mine !== asked || answer === null) return
      if (typeof answer === 'string') refused = answer
      else [credentials, refused] = [answer, null]
      changed(refused)
    },
    /** As the form asks, to see what is saved now. */
    async now(): Promise<readonly Credential[] | null> {
      const answer = await read()
      return typeof answer === 'string' ? null : answer
    },
    /** Takes one out that was deleted, until the next answer says. */
    forget(id: string): void {
      credentials = credentials?.filter((credential) => credential.id !== id) ?? null
    },
    /** Nothing is kept once the view is closed. */
    clear(): void {
      asked++
      credentials = refused = null
    }
  }
}
