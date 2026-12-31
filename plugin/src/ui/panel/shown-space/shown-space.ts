// The shown Space: heading, lease strip, picture and actions. Or, in its place, why there is none.

import type { Space } from '../../../protocol.ts'
import { el, setText } from '../../view/elements/el.ts'
import { onShow } from '../../view/elements/on-show.ts'
import { createLeaseStrip } from '../../view/lease/lease-strip.ts'
import { createScreen, type Refused } from '../../view/screen/screen.ts'
import type { Surface } from '../../view/surface/surface.ts'
import { createActions } from './actions.ts'
import type { ShownModel } from './shown-space-model.ts'

export function createShownSpace(
  surface: Surface,
  { under, onRefused, onLogs }: { under: HTMLElement; onRefused: Refused; onLogs: (spaceId: string) => void }
) {
  const heading = el('h2', { class: 'pk-heading pk-cut', tabIndex: -1 })
  const meta = el('p', { class: 'pk-meta' })
  /** Puts the focus on the shown Space's name, where a key does nothing. */
  const focusName = () => heading.focus({ preventScroll: true })
  const strip = createLeaseStrip(surface)
  const screen = createScreen(surface, { rest: focusName, onRefused, onLogs })
  const actions = createActions(surface, { rest: focusName, onRefused, onLogs })
  const section = el(
    'section',
    { class: 'pk-shown', hidden: true },
    el('div', { class: 'pk-title' }, heading, meta),
    strip.element,
    screen.element,
    actions.element
  )

  const text = el('p', { class: 'pk-empty-text' })
  // `under` is what can be done about there being none.
  const empty = el('div', { class: 'pk-empty' }, text, under)

  const element = el('div', null, section, empty)

  return {
    element,
    /** The lease's live regions, which must stay on show while this part is hidden. */
    announcers: strip.announcers,
    /** What belongs to the computer on show, and where in it a key does nothing. */
    part: section,
    quiet: [heading, strip.words] as HTMLElement[],
    focus: focusName,
    /** Whether that name is on show: not so while there is none, or while Setup stands alone. */
    get named(): boolean {
      return onShow(heading)
    },
    update(model: ShownModel, space: Space | null): void {
      const whole = model.kind === 'space'
      const name = whole ? model.name : ((model.kind === 'setup' && model.holding) || '')
      // Without the whole Space only its name and lease strip stay, if even those.
      // Its question goes first, while the focus can still be placed.
      if (!whole) actions.update(null)
      const going = !name ? [section] : whole ? [] : [screen.element, actions.element]
      if (going.some((part) => part.contains(surface.document.activeElement))) {
        // Hiding does not always blur, and the canvas lets go of held keys when it loses focus.
        ;(surface.document.activeElement as HTMLElement).blur()
      }
      // Start one is pressed under "no computer yet", and goes with it when the computer appears.
      const asked = whole && empty.contains(surface.document.activeElement)
      section.hidden = !name
      meta.hidden = screen.element.hidden = actions.element.hidden = !whole
      empty.hidden = model.kind !== 'text'
      setText(heading, name)
      heading.title = name
      setText(meta, whole ? model.meta : '')
      if (asked) focusName()
      setText(text, model.kind === 'text' ? model.text : '')
      actions.update(whole ? space : null)
    }
  }
}
