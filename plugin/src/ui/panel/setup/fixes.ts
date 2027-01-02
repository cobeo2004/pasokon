// One row at the foot of the sidebar while pasokon is ready and a check has failed. It opens the Setup
// list of just those checks, and never opens or closes by itself.

import type { CheckId } from '../../../protocol.ts'
import { el, setText } from '../../view/elements/el.ts'
import type { Surface } from '../../view/surface/surface.ts'
import { pressButton, turnOff } from '../controls/press-button.ts'
import { fixesModel, fixesText, toFix } from './fixes-model.ts'
import { createSetup } from './setup.ts'

export function createFixes(
  surface: Surface,
  {
    say,
    onGone
  }: {
    say: (text: string) => void
    /** It had the focus, and it has gone. */
    onGone: () => void
  }
) {
  let open = false
  /** What was listed while health was last ok. */
  let listed: ReadonlySet<CheckId> = new Set()
  const toggle = pressButton('', {
    target: () => 'fixes',
    run: () => {
      open = !open
      update()
    }
  })
  const list = createSetup(surface, {
    say,
    model: (input) => fixesModel(input, listed),
    fallback: toggle,
    class: 'pk-fix-list'
  })
  // The list draws itself again when an answer comes in, so whether it is open is kept around it.
  const body = el('div', { hidden: true }, list.element)
  const element = el('section', { class: 'pk-part pk-fixes', hidden: true }, toggle, body)

  function update(): void {
    // An open list stays as it was, without the service in it and with its buttons off.
    if (surface.settling) return list.update()
    const { snapshot, lost } = surface.store
    const had = element.contains(surface.document.activeElement)
    const ready = snapshot?.health.state === 'ok'
    if (ready) {
      const next = new Set(toFix(snapshot, listed))
      if (next.size > listed.size) say(fixesText(next.size))
      listed = next
      if (!next.size) open = false
    }
    element.hidden = !ready || !listed.size
    setText(toggle, fixesText(listed.size))
    toggle.setAttribute('aria-expanded', String(open))
    turnOff(toggle, lost)
    body.hidden = !open
    list.update()
    if (had && element.hidden) onGone()
  }

  return { element, update }
}
