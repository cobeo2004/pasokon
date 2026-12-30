// The sidebar panel (ui-plan section 8): one column, from the top the Space that needs the person,
// the shown Space, then the computers. Each part has a pure model that says what it shows.

import type { OrcaFrameApi } from 'orca/frame'
import { selectSpace } from '../core/state/store.ts'
import { el } from '../view/elements/el.ts'
import { createSurface } from '../view/surface.ts'
import { computersModel } from './computers/computers-model.ts'
import { createAnnouncer } from './controls/announcer.ts'
import { createComputers } from './computers/computers.ts'
import { needsYouModel } from './needs-you/needs-you-model.ts'
import { createNeedsYou } from './needs-you/needs-you.ts'
import { createNewComputer } from './new-computer/new-computer.ts'
import { createStartOne } from './new-computer/start-one.ts'
import { createSetup } from './setup/setup.ts'
import { shownModel } from './shown-space/shown-space-model.ts'
import { createShowWish } from './shown-space/show-wish.ts'
import { createShownSpace } from './shown-space/shown-space.ts'

export function startPanel({ orca, document }: { orca: OrcaFrameApi; document: Document }): void {
  const surface = createSurface({ kind: 'panel', orca, document, choose: selectSpace })
  const news = createAnnouncer()
  const wish = createShowWish(surface)
  /** The person picked a computer, which ends the wait to show another. */
  const show = (spaceId: string) => {
    wish.drop()
    surface.show(spaceId)
  }
  const making = { onStarted: wish.want, onRefused: () => false, say: news.say }
  const startOne = createStartOne(surface, making)
  const newComputer = createNewComputer(surface, making)
  const setup = createSetup(surface, { say: news.say })
  const shown = createShownSpace(surface, { under: startOne.element })
  const needsYou = createNeedsYou((spaceId) => {
    show(spaceId)
    // The row has gone, and its button with it: the focus goes to what was asked for.
    if (needsYou.element.hidden) shown.focus()
  })
  const computers = createComputers(show)

  function render(): void {
    // Showing the computer that was waited for draws everything again.
    if (wish.check()) return
    const { snapshot, lost } = surface.store
    const space = surface.space
    needsYou.update(snapshot ? needsYouModel(snapshot.spaces, space?.id ?? null) : null)
    shown.update(shownModel({ snapshot, lost, space }), space)
    setup.update()
    startOne.update()
    newComputer.update()
    computers.update(snapshot ? computersModel(snapshot, space) : null)
  }

  // The live regions are outside what gets hidden, or their first words go unheard. The lease's come
  // first and the row's last.
  document.body.append(
    el(
      'main',
      { class: 'pk-panel' },
      ...shown.announcers,
      news.element,
      needsYou.element,
      shown.element,
      setup.element,
      computers.element,
      newComputer.element,
      needsYou.live
    )
  )
  surface.onChange(render)
  render()
}
