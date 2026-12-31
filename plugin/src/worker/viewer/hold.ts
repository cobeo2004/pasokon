// The brief hold after a viewer fails, so the other view cannot take its place.

import type { ViewerEnd } from '../../protocol.ts'
import type { Clock } from '../deps.ts'

export const HOLD_MS = 3_000

export type Hold = {
  remember(viewerId: string, panel: string, why: ViewerEnd): void
  blocks(panel: string): boolean
  opened(): void
  closed(viewerId: string): void
  clear(): void
}

export function createHold({ clock }: { clock: Clock }): Hold {
  let state: { viewerId: string; panel: string; until: number } | null = null
  const expire = (): void => {
    if (state && clock.now() >= state.until) state = null
  }
  return {
    remember(viewerId, panel, why) {
      if (why !== 'stream_failed' && why !== 'sidecar_lost' && why !== 'space_stopped') return
      state = { viewerId, panel, until: clock.now() + HOLD_MS }
    },
    blocks(panel) {
      expire()
      return state !== null && state.panel !== panel
    },
    opened() { state = null },
    closed(viewerId) {
      if (state?.viewerId === viewerId) state = null
    },
    clear() { state = null }
  }
}
