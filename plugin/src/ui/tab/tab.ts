// The full tab of a `.pasokon` file (ui-plan section 6): the toolbar, the lease strip, then the
// picture filling what is left, with the More menu's question and the results over it.

import type { OrcaFrameApi } from 'orca/frame'
import { el, setText } from '../view/elements/el.ts'
import type { MenuItem } from '../view/elements/menu.ts'
import { createLeaseStrip } from '../view/lease/lease-strip.ts'
import { createScreen } from '../view/screen/screen.ts'
import { createSpaceMenu } from '../view/space/space-menu.ts'
import { createSurface } from '../view/surface.ts'
import { createClipboard } from './menus/clipboard.ts'
import { createSendKeys } from './menus/send-keys.ts'
import { nothingText, spaceIn } from './space-file.ts'
import { arrange, NARROW } from './toolbar/layout.ts'
import { createMessage } from './toolbar/message.ts'
import { createToolbar } from './toolbar/toolbar.ts'

export function startTab({ orca, document }: { orca: OrcaFrameApi; document: Document }): void {
  const view = document.defaultView!
  const surface = createSurface({
    kind: 'tab',
    orca,
    document,
    // The file alone says which Space.
    choose: (_snapshot, _selection, file) => ({ shownId: spaceIn(file), picked: null })
  })
  const strip = createLeaseStrip(surface)
  const screen = createScreen(surface)
  const narrow = view.matchMedia(NARROW)
  /** What More shows above its own items while the frame is narrow. */
  let lead: MenuItem[] = []
  const more = createSpaceMenu(surface, { remove: false, lead: () => lead })
  const message = createMessage((run, ms) => {
    const timer = view.setTimeout(run, ms)
    return () => view.clearTimeout(timer)
  })
  const clipboard = createClipboard(surface, {
    starting(spaceId) {
      message.clear()
      void more.press(spaceId, null) // what More said had failed is old now
      render()
    },
    ended(spaceId, outcome) {
      if (surface.space?.id === spaceId) message.say(spaceId, outcome)
      render()
    }
  })
  const sendKeys = createSendKeys(surface)
  const toolbar = createToolbar({ clipboard: clipboard.menu, sendKeys: sendKeys.menu, more: more.menu })

  // Both lie over the picture, so that neither a question nor a result moves or resizes it.
  const stage = el(
    'main',
    { class: 'pk-tab-stage' },
    screen.element,
    el('div', { class: 'pk-tab-question' }, more.question),
    el('div', { class: 'pk-tab-said' }, message.element, more.failure)
  )
  const nothing = el('p', { class: 'pk-tab-nothing' })

  function render(): void {
    const space = surface.space
    const arranged = arrange(narrow.matches, { clipboard: clipboard.items(space), sendKeys: sendKeys.items(space) })
    lead = arranged.lead
    toolbar.update(space, arranged)
    more.update(space)
    message.about(space?.id ?? null)
    // Hiding does not always blur, and the canvas lets go of held keys when it loses focus.
    if (!space && stage.contains(document.activeElement)) (document.activeElement as HTMLElement).blur()
    screen.element.hidden = stage.hidden = !space
    nothing.hidden = Boolean(space)
    const { snapshot, lost } = surface.store
    setText(nothing, space ? '' : nothingText({ file: surface.file, known: snapshot !== null, lost }))
  }

  narrow.addEventListener('change', render)
  document.body.append(toolbar.element, strip.element, stage, nothing)
  surface.onChange(render)
  render()
}
