// The stand-in's page key: written for the pages at start, and asked of every request only a person
// may make, as pasokon's worker does. It guards nothing here, so that the pages' side can be tried.

import type { OrcaWorkerApi } from 'orca/worker'
import { PAGE_KEY_SECRET, type Result } from '../../src/protocol.ts'
import { errorText, fail } from '../../src/ui/core/result.ts'
import type { KeyedRequest } from '../../src/ui/view/surface/page-key.ts'

/** What a strict request is told on a Mac that cannot encrypt. */
export const NEEDS_SECRETS = "This needs Orca to keep secrets safely on this Mac, and it can't right now."

/** The type holds the list to the requests whose input has `pageKey`. */
export const GUARDED: Record<KeyedRequest, 'soft' | 'strict'> = {
  'lease.take': 'soft',
  'lease.handBack': 'soft',
  'viewer.open': 'soft',
  'external.prepare': 'soft',
  'clipboard.send': 'soft',
  'clipboard.fetch': 'soft',
  'space.run': 'soft',
  'orphan.run': 'soft',
  'space.create': 'soft',
  'space.logs': 'soft',
  'project.output': 'soft',
  'project.run': 'strict',
  'project.port': 'strict',
  'credential.list': 'soft',
  'credential.save': 'strict',
  'credential.delete': 'strict',
  'credential.answer': 'strict',
  'credential.leftOver': 'strict'
}

export const isGuarded = (name: string): name is KeyedRequest => Object.hasOwn(GUARDED, name)

export function createPageKey(orca: OrcaWorkerApi) {
  let key = ''
  /** False on a Mac that cannot encrypt. */
  let asks = true

  function renew(): void {
    // A Mac that cannot encrypt stays one: nothing is written and no key is asked for.
    if (!asks) return
    key = crypto.randomUUID()
    // Where Orca cannot keep it no page can read it, so none is asked for.
    orca.secrets.set(PAGE_KEY_SECRET, key).catch(() => void (asks = false))
  }
  renew()

  return {
    renew,
    /** Every read fails from now, and no key is asked for. */
    cannotKeep(): void {
      asks = false
      orca.secrets.delete(PAGE_KEY_SECRET).catch(() => {})
      // The preview's store can fail its reads. Orca's has no such switch: there the key is gone.
      ;(orca.secrets as { fail?: () => void }).fail?.()
    },
    /** Why this request is refused, or null. */
    refusal(name: string, given: unknown): Result<never> | null {
      if (!isGuarded(name)) return null
      if (!asks) return GUARDED[name] === 'strict' ? fail('not_supported', NEEDS_SECRETS) : null
      return given === key ? null : fail('not_from_page', errorText('not_from_page'))
    },
    /** True when the request is one of these and came with the key. */
    came: (name: string, given: unknown): boolean => isGuarded(name) && given === key
  }
}

export type PageKey = ReturnType<typeof createPageKey>
