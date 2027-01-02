// The full tab of a `.pasokon` file (ui-plan section 6): the toolbar, the lease strip, then the
// picture filling what is left, with the menus' questions and the results over it, and over the top of
// that a question about a credential.

import type { OrcaFrameApi } from 'orca/frame'
import { createApproval } from '../view/approval/approval.ts'
import { moveFocusOnChange } from '../view/elements/computer-change.ts'
import { el, setText } from '../view/elements/el.ts'
import { timerOn } from '../view/elements/timer.ts'
import { createLeaseStrip } from '../view/lease/lease-strip.ts'
import { createScreen } from '../view/screen/screen.ts'
import { createSpaceMenu } from '../view/space/space-menu.ts'
import { createSurface } from '../view/surface/surface.ts'
import { createClipboard } from './menus/clipboard.ts'
import { createProjectMenu } from './menus/project.ts'
import { createSendKeys } from './menus/send-keys.ts'
import { nothingText, spaceIn } from './space-file.ts'
import { createMessage } from './toolbar/message.ts'
import { createToolbar } from './toolbar/toolbar.ts'

export function startTab({ orca, document }: { orca: OrcaFrameApi; document: Document }): void {
  const view = document.defaultView!
  const surface = createSurface({
    kind: 'tab',
    orca,
    document,
    // The file alone says which Space.
    choose: (snapshot, _selection, file) => ({ shownId: spaceIn(file), focusedId: snapshot.focused?.id ?? null, picked: false })
  })
  // With no computer to show, hiding does not always blur.
  const away = () => (surface.space ? toolbar.name.focus() : (document.activeElement as HTMLElement).blur())
  // Typing never goes on to another computer. As the focus leaves the picture, its held keys go too.
  // Before any part is made, so that it hears of a change before anything is redrawn.
  moveFocusOnChange(surface, {
    parts: () => [toolbar.element, strip.element, stage],
    stays: () => [toolbar.name, strip.words],
    move: away
  })
  const strip = createLeaseStrip(surface)
  // Where a question withdrawn by itself leaves the focus.
  const rest = () => toolbar.name.focus()
  const screen = createScreen(surface, { rest })
  // One question at a time: whichever menu asks takes the other's down.
  const more = createSpaceMenu(surface, { remove: false, rest, onAsk: () => project.cancelQuestion() })
  const message = createMessage(timerOn(view))
  const project = createProjectMenu(surface, {
    rest,
    onAsk: () => more.cancelQuestion(),
    starting(spaceId) {
      message.clear()
      void more.press(spaceId, null)
    },
    changed: () => render(),
    tell: (spaceId, told) => message.say(spaceId, told)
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
  // Its own live region, outside what gets hidden.
  const asked = el('p', { class: 'pk-sr pk-approval-news', 'aria-live': 'polite' })
  const approval = createApproval(surface, { say: (text) => void (asked.textContent = text), rest: away })
  const toolbar = createToolbar({
    project: project.menu,
    clipboard: clipboard.menu,
    sendKeys: sendKeys.menu,
    more: more.menu
  })

  // While a menu asks, this layer takes the pointer. A press beside the question goes nowhere, and
  // takes no focus from it.
  const questions = [more.question, project.question]
  const layer = el('div', { class: 'pk-tab-question' }, ...questions)
  layer.addEventListener('pointerdown', (event) => {
    if (event.target === layer) event.preventDefault()
  })
  // Nor can the keyboard reach what it covers, so the picture's own question cannot be answered too.
  // The card over the picture waits behind any of the three, or two could cover each other's buttons.
  const covered = new view.MutationObserver(() => {
    const menuAsks = questions.some((question) => !question.hidden)
    screen.element.inert = menuAsks
    approval.setBehind(menuAsks || !screen.question.hidden)
  })
  for (const question of [...questions, screen.question]) covered.observe(question, { attributeFilter: ['hidden'] })

  // Both lie over the picture, so that neither a question nor a result moves or resizes it.
  const stage = el(
    'main',
    { class: 'pk-tab-stage' },
    screen.element,
    layer,
    el('div', { class: 'pk-tab-said' }, message.element, more.failure)
  )
  const nothing = el('p', { class: 'pk-tab-nothing' })
  // The card is beside the picture, not in it: no press on it reaches the computer. It is there with
  // no computer on show too.
  const body = el('div', { class: 'pk-tab-body' }, stage, nothing, el('div', { class: 'pk-tab-approval' }, approval.element))
  function render(): void {
    const space = surface.space
    toolbar.update(space, {
      project: project.items(space),
      clipboard: clipboard.items(space),
      sendKeys: sendKeys.items(space)
    })
    more.update(space)
    message.about(space?.id ?? null)
    screen.element.hidden = stage.hidden = !space
    nothing.hidden = Boolean(space)
    const { snapshot, lost } = surface.store
    setText(nothing, space ? '' : nothingText({ file: surface.file, known: snapshot !== null, lost }))
    // Last: it may put the focus on what the others have just drawn.
    approval.update()
  }

  document.body.append(toolbar.element, strip.element, body, asked)
  surface.onChange(render)
  render()
}
