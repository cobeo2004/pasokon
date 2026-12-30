// The external viewer's address, asked for before the press that opens it: Orca refuses a link that
// is not opened straight from the press, so there is no time to ask then. No DOM.

import { errorText } from '../../core/result.ts'
import type { Request } from '../../core/state/store.ts'
import type { External } from './more-model.ts'

/** `key` names the Space and the lease the address was asked under: the address is good for those. */
type Asked =
  | { key: string; kind: 'preparing' }
  | { key: string; kind: 'ready'; url: string; expiresAt: number }
  | { key: string; kind: 'failed'; message: string }

export function createExternalViewer({
  request,
  now,
  setTimer,
  onChange
}: {
  request: Request
  /** The clock `expiresAt` is told by. */
  now: () => number
  setTimer: (run: () => void, ms: number) => () => void
  onChange: () => void
}) {
  let asked: Asked | null = null
  let cancelExpiry: (() => void) | null = null

  function forget(): void {
    cancelExpiry?.()
    cancelExpiry = null
    asked = null
  }

  const usable = (key: string) => asked?.key === key && asked.kind === 'ready' && now() < asked.expiresAt

  return {
    forget,

    /** Asks, unless an address for `key` is here or on its way. */
    prepare(spaceId: string, key: string): void {
      if (usable(key) || (asked?.key === key && asked.kind === 'preparing')) return
      forget()
      const mine: Asked = (asked = { key, kind: 'preparing' })
      const settle = (next: Asked) => {
        if (asked !== mine) return // another was asked for meanwhile
        asked = next
        if (next.kind === 'ready') {
          cancelExpiry = setTimer(() => {
            forget()
            onChange()
          }, next.expiresAt - now())
        }
        onChange()
      }
      const broken = () => settle({ key, kind: 'failed', message: errorText('backend_failed') })
      request('external.prepare', { spaceId }).then((result) => {
        if (!result.ok) return settle({ key, kind: 'failed', message: result.error.message })
        const { url, expiresAt } = result.value
        // Taken as expired at once, it would be asked for again for as long as the menu is open.
        if (expiresAt <= now()) return broken()
        settle({ key, kind: 'ready', url, expiresAt })
      }, broken)
    },

    /** True when nothing has been asked for `key`, or what came has expired. */
    unasked(key: string): boolean {
      return asked?.key !== key
    },

    state(key: string): External {
      if (usable(key)) return { kind: 'ready' }
      return asked?.key === key && asked.kind === 'failed'
        ? { kind: 'failed', message: asked.message }
        : { kind: 'preparing' }
    },

    /** The address, to open now. The link works once, so it is not kept. */
    take(key: string): string | null {
      if (!usable(key) || asked?.kind !== 'ready') return null
      const { url } = asked
      forget()
      return url
    }
  }
}
