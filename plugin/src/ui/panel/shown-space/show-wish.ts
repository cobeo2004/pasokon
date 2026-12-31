// A computer just made or re-attached is shown as soon as a Snapshot holds it, unless the person has
// picked another since asking for it, or too long has passed. Of several asked for, the newest wins.
// While they control the one on show it is only said: the panel never leaves that by itself. One
// asked for earlier and ready later is then said too, but never shown.

import type { Surface } from '../../view/surface/surface.ts'

const HOLDS_MS = 10_000

export function createShowWish(surface: Surface, { say }: { say: (text: string) => void }) {
  const view = surface.document.defaultView!
  /** What is waited for, each with the timer that ends its wait. */
  const waiting = new Map<string, number>()
  /** The one of them to show. The others are only said. */
  let wanted: string | null = null
  /** Counts what the person picked, so one picked while an answer is awaited counts too. */
  let picks = 0
  /** Numbers the asks, and keeps the newest of them that has been answered with a computer. */
  let asks = 0
  let answered = 0

  function end(id: string): void {
    view.clearTimeout(waiting.get(id))
    waiting.delete(id)
  }

  function waitFor(id: string): void {
    end(id)
    waiting.set(id, view.setTimeout(() => end(id), HOLDS_MS))
  }

  /** Shows the wanted one if it is here now, says what else is ready, and says whether it showed one. */
  function check(): boolean {
    // A Take Control on its way has not said yet whose the one on show is.
    if (surface.busy === 'taking') return false
    // The wanted one last, so that its words are the ones heard.
    const ready: string[] = []
    let shown = false
    for (const id of [...waiting.keys()].sort((a, b) => Number(a === wanted) - Number(b === wanted))) {
      const found = surface.store.snapshot?.spaces.find((space) => space.id === id)
      if (!found) continue
      end(id)
      const on = surface.space
      if (on && on.id !== id && on.lease.owner === 'human') ready.push(`${found.name} is ready to show.`)
      else if (id === wanted) {
        surface.show(id)
        shown = true
      }
    }
    if (ready.length) say(ready.join(' '))
    return shown
  }

  function want(spaceId: string): void {
    wanted = spaceId
    waitFor(spaceId)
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
        if (at !== picks) return
        if (number < answered) {
          waitFor(spaceId)
          return void check()
        }
        answered = number
        want(spaceId)
      }
    },
    /** The person has picked a computer. */
    drop(): void {
      picks++
      for (const id of [...waiting.keys()]) end(id)
    }
  }
}
