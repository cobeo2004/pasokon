// Taking control and handing it back, why either failed, and whether the external viewer was opened.

import type { Failure, Lease, Result, Space } from '../../../protocol.ts'
import { errorText, fail } from '../../core/result.ts'
import type { createStore, Request } from '../../core/state/store.ts'
import { ask } from './bridge.ts'
import { focusKept } from './focus-kept.ts'
import type { createInput } from './input.ts'
import type { createShownSpace } from './shown-space.ts'

export function createControl({
  request,
  store,
  shown,
  input,
  canvas,
  document,
  onStartRefused,
  changed,
  update,
  isDisposed
}: {
  request: Request
  store: Pick<ReturnType<typeof createStore>, 'refresh'>
  shown: ReturnType<typeof createShownSpace>
  input: ReturnType<typeof createInput>
  canvas: HTMLCanvasElement
  document: Document
  onStartRefused?: (spaceId: string, error: Failure) => boolean
  changed: () => void
  update: () => void
  isDisposed: () => boolean
}) {
  let busy: 'taking' | 'handing' | null = null
  let externalOpened = false
  let leaseError: string | null = null
  /** Why the start that came with taking control was refused. It holds only while the Space is paused. */
  let startError: string | null = null
  /** The Space as it was when the lease last moved. */
  let boundSpace: Space | null = null

  /** A stale lease says nothing: the next Snapshot shows who has control. */
  function refused<T>(spaceId: string, result: Result<T>): void {
    // One Space's failure is not said on another.
    if (!result.ok && result.error.code !== 'stale_lease' && shown.id === spaceId) leaseError = result.error.message
  }

  async function takeControl(): Promise<Result<{ lease: Lease; startError?: Failure }>> {
    const space = shown.space()
    if (!space || busy) return fail('space_busy', errorText('space_busy'))
    const mayFocus = focusKept(document, canvas)
    busy = 'taking'
    leaseError = startError = null
    changed()
    const result = await ask(request('lease.take', { spaceId: space.id }))
    const may = mayFocus() // at once, whatever the answer: it also stops listening
    busy = null
    // Closed meanwhile: there is nothing left to tell, and nothing to give the focus to.
    if (isDisposed()) return result
    if (result.ok) {
      shown.accept(space.id, result.value.lease)
      if (shown.id === space.id && may) canvas.focus({ preventScroll: true })
      const why = result.value.startError
      if (why && !onStartRefused?.(space.id, why) && shown.id === space.id) {
        startError = why.message
        changed()
      }
    } else {
      refused(space.id, result)
      update()
    }
    return result
  }

  async function handBack(note: string): Promise<Result<{ lease: Lease }>> {
    const space = shown.space()
    if (!space || busy || space.lease.owner === 'agent') return fail('space_busy', errorText('space_busy'))
    busy = 'handing' // no more input from here on
    leaseError = startError = null
    changed()
    input.letGo()
    // Hand back even if this does not drain: the backend releases what is held when the lease moves.
    await input.drain()
    // Nothing more may leave once it is asked for, a release being tried again included.
    const dropped = input.pause()
    const result = await ask(request('lease.handBack', { spaceId: space.id, epoch: space.lease.epoch, note }))
    busy = null
    if (result.ok) shown.accept(space.id, result.value.lease)
    else {
      if (result.error.code === 'stale_lease') void store.refresh()
      else if (dropped && shown.id === space.id) input.sayLost()
      refused(space.id, result)
      update()
      // The person still has the Space, unless the lease moved, so what is owed goes now.
      if (input.reachable() && result.error.code !== 'stale_lease') input.releaseOwed()
    }
    return result
  }

  return {
    takeControl,
    handBack,
    get busy() {
      return busy
    },
    get leaseError() {
      return leaseError ?? startError
    },
    get externalOpened() {
      return externalOpened
    },
    setExternalOpened(opened: boolean): void {
      externalOpened = opened
      changed()
    },
    /** A new lease: what was said of the old one goes. */
    leaseMoved(space: Space | null): void {
      // The external viewer closes on a hand back: of the person's control, or of an agent's request
      // that nobody took. Not when control comes to the person.
      const handedBack =
        boundSpace?.lease.owner === 'human' ||
        (boundSpace?.lease.owner === 'agent_requested_human' && space?.lease.owner === 'agent')
      if (space?.id !== boundSpace?.id || handedBack) externalOpened = false
      boundSpace = space
      leaseError = startError = null
    },
    /** A refused start is said only while the Space is paused. */
    statusSeen(space: Space | null): void {
      if (space?.status.kind !== 'suspended') startError = null
    }
  }
}
