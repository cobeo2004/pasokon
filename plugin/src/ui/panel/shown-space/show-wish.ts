// A computer just made or re-attached is shown as soon as a Snapshot holds it, unless the person has
// picked another since asking for it, or too long has passed. Of several asked for, the newest wins.
// While they control the one on show it is only said: the panel never leaves that by itself.

import type { Surface } from '../../view/surface/surface.ts'

const HOLDS_MS = 10_000

export function createShowWish(surface: Surface, { say }: { say: (text: string) => void }) {
  const view = surface.document.defaultView!
  let wanted: string | null = null
  let timer = 0
  /** Counts what the person picked, so one picked while an answer is awaited counts too. */
  let picks = 0
  /** Numbers the asks, and keeps the newest of them that has been answered with a computer. */
  let asks = 0
  let answered = 0

  function drop(): void {
    wanted = null
    view.clearTimeout(timer)
  }

  /** Shows it if it is here now, or says that it is, and says whether it showed it. */
  function check(): boolean {
    const id = wanted
    const found = id === null ? undefined : surface.store.snapshot?.spaces.find((space) => space.id === id)
    // A Take Control on its way has not said yet whose the one on show is.
    if (!found || surface.busy === 'taking') return false
    drop()
    const on = surface.space
    if (on && on.id !== found.id && on.lease.owner === 'human') {
      say(`${found.name} is ready to show.`)
      return false
    }
    surface.show(found.id)
    return true
  }

  function want(spaceId: string): void {
    drop()
    wanted = spaceId
    timer = view.setTimeout(drop, HOLDS_MS)
    check()
  }

  return {
    want,
    check,
    /**
     * Called as a computer is asked for. What it answers shows the one that came, if none was picked
     * since and no later ask has been answered first.
     */
    ask(): (spaceId: string) => void {
      const at = picks
      const number = ++asks
      return (spaceId) => {
        if (at !== picks || number < answered) return
        answered = number
        want(spaceId)
      }
    },
    /** The person has picked a computer. */
    drop(): void {
      picks++
      drop()
    }
  }
}
