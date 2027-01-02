// Which Space is on show: the selection, and the lease answer the Snapshot has not caught up with.

import type { Lease, Snapshot, Space } from '../../../protocol.ts'
import { NO_SELECTION, pickSpace, type Selection } from '../../core/state/selection.ts'
import type { createStore, Request } from '../../core/state/store.ts'

export function createSelectedSpace({
  store,
  request,
  update,
  isDisposed
}: {
  store: Pick<ReturnType<typeof createStore>, 'snapshot' | 'apply'>
  request: Request
  update: () => void
  isDisposed: () => boolean
}) {
  let selection = NO_SELECTION
  /** A lease answer that the Snapshot has not caught up with. */
  let answered: { spaceId: string; lease: Lease } | null = null

  function shownSpace(): Space | null {
    const found = store.snapshot?.spaces.find((space) => space.id === selection.shownId)
    if (!found) return null
    const newer = answered?.spaceId === found.id && answered.lease.epoch > found.lease.epoch
    return newer ? { ...found, lease: answered!.lease } : found
  }

  return {
    get id() {
      return selection.shownId
    },
    /** The shown Space with the newest lease known. */
    space: shownSpace,
    /** Takes what `choose` answers for this Snapshot. */
    choose(snapshot: Snapshot, choose: (snapshot: Snapshot, selection: Selection) => Selection): void {
      // A lease answer counts here too, or a Snapshot made before it could leave the Space just taken.
      const known = shownSpace()
      const spaces = snapshot.spaces.map((space) => (known && space.id === known.id ? known : space))
      selection = choose({ ...snapshot, spaces }, selection)
    },
    /** The person picked a Space. */
    pick(snapshot: Snapshot, spaceId: string): void {
      selection = pickSpace(snapshot, spaceId)
    },
    /** A lease answer counts at once. A fresh `state.get` then has the last word. */
    accept(spaceId: string, lease: Lease): void {
      if (isDisposed()) return
      const mine = { spaceId, lease }
      answered = mine
      update()
      request('state.get').then(
        (snapshot) => {
          if (isDisposed()) return
          if (answered === mine) answered = null
          store.apply(snapshot)
          update()
        },
        () => {} // the answer stands until a Snapshot with its epoch arrives
      )
    }
  }
}
