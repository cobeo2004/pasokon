// The More menu of one Space with all it needs: its question, the operations, the external viewer and
// the line that says what failed. A surface places the three elements where it wants them.

import type { Result, Space } from '../../../protocol.ts'
import { done, errorText, fail } from '../../core/result.ts'
import { createConfirm } from '../elements/confirm.ts'
import { el, setText } from '../elements/el.ts'
import { createMenu, type MenuItem } from '../elements/menu.ts'
import type { Surface } from '../surface.ts'
import { confirmText } from '../words.ts'
import { createExternalViewer } from './external-viewer.ts'
import { moreItems, type MoreId } from './more-model.ts'

const NO_BROWSER = "Couldn't open the browser."

export function createSpaceMenu(
  surface: Surface,
  {
    remove,
    lead
  }: {
    remove: boolean
    /** A surface's own items, above these. Their ids must differ from these items' and each other. */
    lead?: () => MenuItem[]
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
    setTimer: (run, ms) => {
      const timer = view.setTimeout(run, ms)
      return () => view.clearTimeout(timer)
    },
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
    moreItems(of, state, { remove, lost: surface.store.lost })
  const wantsAddress = (of: Space) => itemsOf(of, { kind: 'ready' }).some((i) => i.id === 'external' && !i.disabled)

  /**
   * One press of a button on this Space: what failed before is cleared, and if this answer is a
   * refusal it is said, unless another press has followed. Nothing to wait for: pass null.
   */
  async function press(spaceId: string, answer: Promise<Result<unknown>> | null): Promise<void> {
    const mine = ++presses
    failed = null
    render()
    if (!answer) return
    const result = await answer.catch(() => fail('backend_failed', errorText('backend_failed')))
    if (result.ok || mine !== presses) return
    failed = { spaceId, message: result.error.message }
    render()
  }

  function openExternal(on: Space): void {
    const url = external.take(keyOf(on))
    // Nothing is awaited before this: Orca refuses a link that does not come from the press.
    const opening = url === null ? null : surface.openExternal(url)
    const refused = () => fail('backend_failed', NO_BROWSER)
    const answer = opening?.then((result) => {
      if (!result.opened) return refused()
      // The Space may have been left while Orca was asking.
      if (space?.id === on.id) surface.externalOpened = true
      return done(null)
    }, refused)
    void press(on.id, answer ?? null)
  }

  function run(id: MoreId): void {
    const on = space
    if (!on) return
    if (id === 'external') return openExternal(on)
    const go = () => void press(on.id, surface.request('space.run', { spaceId: on.id, op: id }))
    if (id !== 'stop' && id !== 'reset' && id !== 'delete') return go()
    confirm.ask({
      ...confirmText(id, on),
      opener: menu.button,
      onAnswer: (yes) => {
        asking = null
        if (yes) go()
      }
    })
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
    const held = surface.document.activeElement as HTMLElement | null
    menu.update([...(lead?.() ?? []), ...items.map((item) => ({ ...item, run: () => run(item.id) }))])
    // An item that changed place was moved, which drops its focus and hands it to a neighbour.
    if (held && menu.element.contains(held) && surface.document.activeElement !== held) held.focus()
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
    update(next: Space | null): void {
      // The address leads to the desktop that was running: one that stops comes back somewhere else.
      if (next?.id !== space?.id || next?.status.kind !== 'running') external.forget()
      // A menu left open would act on a Space other than the one it was opened for.
      if (next?.id !== space?.id && menuOpen()) {
        const had = menu.element.contains(surface.document.activeElement)
        menu.close()
        if (had) menu.button.focus()
      }
      space = next
      render()
    }
  }
}
