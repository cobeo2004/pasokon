// Under the shown Space's picture: Open Full Tab, the More menu, its questions and what failed.

import type { Result, Space } from '../../../protocol.ts'
import { errorText, fail } from '../../core/result.ts'
import { createConfirm } from '../../view/elements/confirm.ts'
import { el, setText } from '../../view/elements/el.ts'
import { createMenu } from '../../view/elements/menu.ts'
import type { Surface } from '../../view/surface.ts'
import { confirmText } from '../../view/words.ts'
import { createExternalViewer } from '../../view/space/external-viewer.ts'
import { moreItems, type MoreId } from '../../view/space/more-model.ts'

export function createActions(surface: Surface) {
  const view = surface.document.defaultView!
  const openTab = el('button', { type: 'button', class: 'pk-button pk-open-tab' }, 'Open Full Tab')
  const menu = createMenu({ label: 'More' })
  const confirm = createConfirm()
  // Always in the page: a live region that appears with its text is not announced.
  const failure = el('p', { class: 'pk-error pk-failure', 'aria-live': 'polite' })
  const element = el(
    'div',
    { class: 'pk-actions-box' },
    el('div', { class: 'pk-bar' }, openTab, menu.element),
    confirm.element,
    failure
  )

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
  /** The external viewer is offered and could open, so its address is worth asking for. */
  const wantsAddress = (of: Space) => moreItems(of, { kind: 'ready' }).some((i) => i.id === 'external' && !i.disabled)

  /** A new press: what failed before is over. Answers with the way to report this one. */
  function press(spaceId: string): (message: string) => void {
    const mine = ++presses
    failed = null
    render()
    return (message) => {
      if (mine !== presses) return
      failed = { spaceId, message }
      render()
    }
  }

  async function send(answer: Promise<Result>, report: (message: string) => void): Promise<void> {
    const result = await answer.catch(() => fail('backend_failed', errorText('backend_failed')))
    if (!result.ok) report(result.error.message)
  }

  function run(id: MoreId): void {
    const on = space
    if (!on) return
    const spaceId = on.id
    if (id === 'external') {
      const url = external.take(keyOf(on))
      // Nothing is awaited before this: Orca refuses a link that does not come from the press.
      const opening = url === null ? null : surface.openExternal(url)
      const report = press(spaceId)
      if (!opening) return
      opening.catch(() => report(errorText('backend_failed')))
      surface.externalOpened = true
      return
    }
    const go = () => void send(surface.request('space.run', { spaceId, op: id }), press(spaceId))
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
    asking = { spaceId, id }
  }

  function render(): void {
    if (space && menuOpen() && wantsAddress(space) && external.unasked(keyOf(space))) {
      external.prepare(space.id, keyOf(space))
    }
    const items = space ? moreItems(space, external.state(keyOf(space))) : []
    // A question whose action has gone, or can no longer run, is withdrawn.
    if (asking && (asking.spaceId !== space?.id || items.find((i) => i.id === asking!.id)?.disabled !== null)) {
      confirm.cancel()
    }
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

  openTab.addEventListener('click', () => {
    if (space) void send(surface.request('tab.open', { spaceId: space.id }), press(space.id))
  })

  return {
    element,
    update(next: Space | null): void {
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
