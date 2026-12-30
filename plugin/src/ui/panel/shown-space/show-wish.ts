// A computer just made or re-attached is shown as soon as a Snapshot holds it, unless the person has
// shown another first or too long has passed.

import type { Surface } from '../../view/surface.ts'

const HOLDS_MS = 10_000

export function createShowWish(surface: Surface) {
  const view = surface.document.defaultView!
  let wanted: string | null = null
  let timer = 0

  function drop(): void {
    wanted = null
    view.clearTimeout(timer)
  }

  /** Shows it if it is here now, and says whether it did. */
  function check(): boolean {
    const id = wanted
    if (id === null || !surface.store.snapshot?.spaces.some((space) => space.id === id)) return false
    drop()
    surface.show(id)
    return true
  }

  return {
    want(spaceId: string): void {
      drop()
      wanted = spaceId
      timer = view.setTimeout(drop, HOLDS_MS)
      check()
    },
    check,
    drop
  }
}
