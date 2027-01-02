// The one page-key wrapper and the list of requests it guards at registration.

import type { Result } from '../../protocol.ts'
import { PAGE_KEY_REQUIRED, type PageKey } from '../page-key.ts'
import { isRecord } from './input.ts'

export type GuardKind = 'soft' | 'strict'

export type GuardedName =
  | 'lease.take'
  | 'lease.handBack'
  | 'viewer.open'
  | 'external.prepare'
  | 'clipboard.send'
  | 'clipboard.fetch'
  | 'space.run'
  | 'orphan.run'
  | 'space.create'
  | 'space.logs'
  | 'project.output'
  | 'project.run'
  | 'project.port'
  | 'credential.list'
  | 'credential.save'
  | 'credential.delete'
  | 'credential.answer'
  | 'credential.leftOver'

export const GUARDED_REQUESTS: Readonly<Record<GuardedName, GuardKind>> = {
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

export const NOT_FROM_PAGE_MESSAGE = 'Press it again in Pasokon.'

export const notFromPage = (): Result<never> => ({
  ok: false,
  error: { code: 'not_from_page', message: NOT_FROM_PAGE_MESSAGE }
})

export const NEEDS_SECRETS_MESSAGE =
  "This needs Orca to keep secrets safely on this Mac, and it can't right now."

/** Not `not_from_page`: reading the secret again cannot help, so the page shows it. */
const needsSecrets = (): Result<never> => ({
  ok: false,
  error: { code: 'not_supported', message: NEEDS_SECRETS_MESSAGE }
})

export const isGuarded = (name: string): name is GuardedName =>
  Object.hasOwn(GUARDED_REQUESTS, name)

const keyOf = (raw: unknown): unknown => (isRecord(raw) ? raw.pageKey : undefined)

export function createPageKeyGuard(pageKey: PageKey, required: boolean = PAGE_KEY_REQUIRED) {
  return async (name: GuardedName, raw: unknown): Promise<Result<never> | null> => {
    const kind = GUARDED_REQUESTS[name]
    await pageKey.wait()
    const state = pageKey.check(keyOf(raw))
    if (state === 'ok') return null
    if (state === 'unavailable') return kind === 'strict' ? needsSecrets() : null
    if (kind === 'soft' && state === 'missing' && !required) return null
    const read = await pageKey.held()
    // A store that fails gives the page no key, so pressing again cannot help. One that is only
    // slow may well answer the page's next read.
    if (kind === 'strict') return read === 'failed' ? needsSecrets() : notFromPage()
    // Never refuse the person for a store that is slow or failing.
    return read === 'held' ? notFromPage() : null
  }
}
