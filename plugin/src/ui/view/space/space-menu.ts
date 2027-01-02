// The More menu of one Space with all it needs: its question, the operations, the external viewer and
// the line that says what failed. A surface places the three elements where it wants them.

import type { Result, Space } from '../../../protocol.ts'
import { answered, done, fail } from '../../core/result.ts'
import { createConfirm } from '../elements/confirm.ts'
import { el, setText } from '../elements/el.ts'
import { createMenu } from '../elements/menu.ts'
import { timerOn } from '../elements/timer.ts'
import type { Refused, SpaceRun } from '../screen/screen.ts'
import type { Surface } from '../surface/surface.ts'
import { confirmText } from '../words.ts'
import { createExternalViewer } from './external-viewer.ts'
import { moreItems, type MoreId } from './more-model.ts'

const NO_BROWSER = "Couldn't open the browser."

/** How far each owner is along the way from the agent to the person. */
const WAY = { agent: 0, agent_requested_human: 1, human: 2 } as const

export function createSpaceMenu(
  surface: Surface,
  {
    remove,
    rest,
    onRefused,
    onLogs,
    onAsk
  }: {
    remove: boolean
    /** Puts the focus on the name of the computer on show, as a question withdrawn by itself does. */
    rest: () => void
    onRefused?: Refused
    onLogs?: (spaceId: string) => void
    /** A question is about to be asked here, so any other one on the surface goes. */
    onAsk?: () => void
  }
) {
  const view = surface.document.defaultView!
  const menu = createMenu({ label: 'More' })
  const confirm = createConfirm()
  // Always in the page: a live region that appears with its text is not announced.
  const failure = el('p', { class: 'pk-error pk-failure', 'aria-live': 'polite' })

  const external = createExternalViewer({
    request: surface.request,
    now: () => Date.now(),
    setTimer: timerOn(view),
    onChange: render
  })

  /** The Space on show, or null while none is. */
  let space: Space | null = null
  let asking: { spaceId: string; id: MoreId } | null = null
  let failed: { spaceId: string; message: string } | null = null
  /** Counts presses, so a late answer to an earlier one says nothing. */
  let presses = 0

  const keyOf = ({ id, lease }: Space) => `${id}:${lease.epoch}`
  const menuOpen = () => menu.button.getAttribute('aria-expanded') === 'true'
  const itemsOf = (of: Space, state = external.state(keyOf(of))) =>
    moreItems(of, state, { remove, lost: surface.store.lost, ready: surface.ready, onLogs })
  const wantsAddress = (of: Space) => itemsOf(of, { kind: 'ready' }).some((i) => i.id === 'external' && !i.disabled)

  /**
   * One press of a button on this Space: what failed before is cleared, and if this answer is a
   * refusal it is said, unless another request has followed. Nothing to wait for: pass null. A refusal
   * of `space.run` is offered to `onRefused` first.
   */
  async function press(spaceId: string, answer: Promise<Result<unknown>> | null, op?: SpaceRun): Promise<void> {
    failed = null
    render()
    if (!answer) return
    const mine = ++presses
    const result = await answered(answer)
    if (result.ok || mine !== presses || (op && onRefused?.(spaceId, op, result.error))) return
    failed = { spaceId, message: result.error.message }
    render()
  }

  /**
   * The viewer closes on a hand back. So a lease that has moved has closed it, unless every move was
   * towards the person: from the agent to its request, or on to the person taking control.
   */
  function stillOpen(on: Space): boolean {
    if (space?.id !== on.id) return false
    return space.lease.epoch - on.lease.epoch <= WAY[space.lease.owner] - WAY[on.lease.owner]
  }

  function openExternal(on: Space): void {
    const url = external.take(keyOf(on))
    // Nothing is awaited before this: Orca refuses a link that does not come from the press.
    const opening = url === null ? null : surface.openExternal(url)
    const refused = () => fail('backend_failed', NO_BROWSER)
    const answer = opening?.then((result) => {
      // The person's own no is not a failure.
      if (!result.opened) return result.reason === 'cancelled' ? done(null) : refused()
      // Orca may have been asking for a while.
      if (stillOpen(on)) surface.externalOpened = true
      return done(null)
    }, refused)
    void press(on.id, answer ?? null)
  }

  function run(id: MoreId): void {
    const on = space
    if (!on) return
    if (id === 'external') return openExternal(on)
    if (id === 'logs') return onLogs?.(on.id)
    const go = () => void press(on.id, surface.request('space.run', { spaceId: on.id, op: id }), id)
    if (id !== 'stop' && id !== 'reset' && id !== 'delete') return go()
    onAsk?.()
    confirm.ask(
      {
        ...confirmText(id, on),
        opener: menu.button,
        onAnswer: (yes) => {
          asking = null
          if (yes) go()
        }
      },
      rest
    )
    // Set afterwards: asking first answers any question still open, which clears this.
    asking = { spaceId: on.id, id }
  }

  function render(): void {
    if (space && menuOpen() && wantsAddress(space) && external.unasked(keyOf(space))) {
      external.prepare(space.id, keyOf(space))
    }
    const items = space ? itemsOf(space) : []
    // A question whose action has gone, or can no longer run, is withdrawn.
    if (asking && (asking.spaceId !== space?.id || items.find((i) => i.id === asking!.id)?.disabled !== null)) {
      confirm.cancel()
    }
    // A computer with nothing to offer has no button. With none on show the menu stays as it is.
    menu.element.hidden = space !== null && items.length === 0
    menu.update(items.map((item) => ({ ...item, run: () => run(item.id) })))
    if (failed && failed.spaceId !== space?.id) failed = null
    setText(failure, failed?.message ?? '')
  }

  /** Opening the menu is when the address is asked for, and asked for again after a refusal. */
  function opened(): void {
    if (!space || !menuOpen() || !wantsAddress(space)) return
    external.prepare(space.id, keyOf(space))
    render()
  }
  // After the menu's own handlers, which have opened it by now.
  menu.button.addEventListener('click', opened)
  menu.button.addEventListener('keydown', opened)

  return {
    menu: menu.element,
    question: confirm.element,
    failure,
    press,
    cancelQuestion: (): void => confirm.cancel(),
    update(next: Space | null): void {
      // The address leads to the desktop that was running: one that stops comes back somewhere else.
      if (next?.id !== space?.id || next?.status.kind !== 'running') external.forget()
      // A menu left open would act on a Space other than the one it was opened for.
      // The page then places the focus, and never on its button (elements/computer-change.ts).
      if (next?.id !== space?.id && menuOpen()) menu.close()
      space = next
      render()
    }
  }
}
