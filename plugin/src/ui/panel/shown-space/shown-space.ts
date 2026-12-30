// The shown Space: heading, lease strip, picture and actions. Or, in its place, why there is none.

import type { Space } from '../../../protocol.ts'
import { el, setText } from '../../view/elements/el.ts'
import { createLeaseStrip } from '../../view/lease/lease-strip.ts'
import { createScreen } from '../../view/screen/screen.ts'
import type { Surface } from '../../view/surface.ts'
import { createActions } from './actions.ts'
import type { ShownModel } from './shown-space-model.ts'

export function createShownSpace(surface: Surface) {
  const heading = el('h2', { class: 'pk-heading pk-cut', tabIndex: -1 })
  const meta = el('p', { class: 'pk-meta' })
  const strip = createLeaseStrip(surface)
  const screen = createScreen(surface)
  const actions = createActions(surface)
  const section = el(
    'section',
    { class: 'pk-shown', hidden: true },
    el('div', { class: 'pk-title' }, heading, meta),
    strip.element,
    screen.element,
    actions.element
  )

  const text = el('p', { class: 'pk-empty-text' })
  const checkTitle = el('p', { class: 'pk-check-title' })
  const checkDetail = el('p', { class: 'pk-check-detail' })
  // Slice 4 puts the full setup list here, in place of the first failed check.
  const empty = el('div', { class: 'pk-empty' }, text, checkTitle, checkDetail)

  const element = el('div', null, section, empty)

  return {
    element,
    /** Puts the focus on the shown Space's name. */
    focus(): void {
      heading.focus({ preventScroll: true })
    },
    update(model: ShownModel, space: Space | null): void {
      const shown = model.kind === 'space'
      if (!shown && section.contains(surface.document.activeElement)) {
        // Hiding does not always blur, and the canvas lets go of held keys when it loses focus.
        ;(surface.document.activeElement as HTMLElement).blur()
      }
      section.hidden = !shown
      empty.hidden = shown
      setText(heading, shown ? model.name : '')
      heading.title = shown ? model.name : ''
      setText(meta, shown ? model.meta : '')
      setText(text, model.kind === 'text' ? model.text : '')
      const check = model.kind === 'text' ? model.check : null
      checkTitle.hidden = !check
      setText(checkTitle, check?.title ?? '')
      checkDetail.hidden = !check?.detail
      setText(checkDetail, check?.detail ?? '')
      actions.update(shown ? space : null)
    }
  }
}
