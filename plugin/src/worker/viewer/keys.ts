// Key frame requests: at most one a second and one at a time per viewer.

import { TIMEOUTS, type Client } from '../daemon/client.ts'
import type { Clock } from '../deps.ts'

const KEY_GAP_MS = 1_000

export type KeyRequests = {
  request(viewer: object, viewerId: string): void
  forget(viewer: object): void
}

export function createKeyRequests({
  clock,
  client
}: {
  clock: Clock
  client: Client
}): KeyRequests {
  let state: { viewer: object; lastAt: number; inFlight: boolean } | null = null
  return {
    request(viewer, viewerId) {
      if (state?.viewer !== viewer) state = { viewer, lastAt: -Infinity, inFlight: false }
      const current = state
      if (current.inFlight) return
      const now = clock.now()
      if (now - current.lastAt < KEY_GAP_MS) return
      current.lastAt = now
      current.inFlight = true
      try {
        void client.post(`/viewers/${encodeURIComponent(viewerId)}/key`, {}, TIMEOUTS.rest)
          .then(() => {}, () => {})
          .then(() => { if (state === current) current.inFlight = false })
      } catch {
        current.inFlight = false
      }
    },
    forget(viewer) {
      if (state?.viewer === viewer) state = null
    }
  }
}
