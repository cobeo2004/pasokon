// Which computer a surface's picture follows: when its viewer is opened or closed, and how long a
// person's ask for it holds.

import type { Snapshot } from '../../../protocol.ts'
import type { Selection } from '../../core/state/selection.ts'
import type { createStore } from '../../core/state/store.ts'
import type { createViewerClient } from '../../core/viewer/viewer-client.ts'
import type { createSelectedSpace } from './selected-space.ts'

/** The picture's shape before the first frame: 16:10. */
export const BLANK = { width: 1280, height: 800 }

export function createFollow({
  store,
  shown,
  client,
  canvas,
  now,
  choose,
  askSpent,
  update
}: {
  store: Pick<ReturnType<typeof createStore>, 'snapshot'>
  shown: ReturnType<typeof createSelectedSpace>
  client: ReturnType<typeof createViewerClient>
  canvas: HTMLCanvasElement
  now: () => number
  /** Which Space to show for this Snapshot. */
  choose: (snapshot: Snapshot, selection: Selection) => Selection
  /** True once what follows can no longer be what the person asked for. */
  askSpent: () => boolean
  update: () => void
}) {
  /** The Space the viewer client was last opened for. */
  let followed: string | null = null
  /**
   * Opening the surface and picking a Space are a person asking; what follows by itself is not. When
   * the ask not yet acted on was made: the viewer client says how long one holds.
   */
  let askedAt: number | null = now()

  return {
    get followed() {
      return followed
    },
    /** Watches the chosen Space. The client itself reopens one that stops and starts again. */
    watch(): void {
      const snapshot = store.snapshot
      if (!snapshot) return
      shown.choose(snapshot, choose)
      if (followed !== null && shown.id !== followed) {
        followed = null
        client.close()
        canvas.width = BLANK.width // also clears the old picture
        canvas.height = BLANK.height
      }
      client.onSnapshot(snapshot)
      const space = shown.space()
      if (!followed && space?.status.kind === 'running' && snapshot.health.state === 'ok') {
        followed = space.id
        client.open(space.id, askedAt !== null, askedAt ?? undefined)
      }
      // An ask is for this moment only, or a Space that starts much later would take the picture from
      // another surface. The tab's moment is when its file is in.
      if (askSpent()) askedAt = null
    },
    /** The person picked a Space. */
    show(spaceId: string): void {
      const snapshot = store.snapshot
      if (!snapshot) return
      askedAt = now()
      const gone = client.state.kind === 'ended' || client.state.kind === 'failed'
      shown.pick(snapshot, spaceId)
      if (spaceId === followed && gone) client.open(spaceId, true)
      update()
    },
    /** Show here, and Try again: the person asks for the picture. */
    showHere(): void {
      if (followed) client.open(followed, true)
    }
  }
}
