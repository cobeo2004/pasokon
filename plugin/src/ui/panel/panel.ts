// The sidebar panel (ui-plan section 8): one column, from the top the Space that needs the person,
// the shown Space, then the computers. Each part has a pure model that says what it shows.

import type { OrcaFrameApi } from 'orca/frame'
import { selectSpace } from '../core/state/store.ts'
import { el } from '../view/elements/el.ts'
import { createSurface } from '../view/surface.ts'
import { computersModel } from './computers/computers-model.ts'
import { createComputers } from './computers/computers.ts'
import { needsYouModel } from './needs-you/needs-you-model.ts'
import { createNeedsYou } from './needs-you/needs-you.ts'
import { shownModel } from './shown-space/shown-space-model.ts'
import { createShownSpace } from './shown-space/shown-space.ts'

export function startPanel({ orca, document }: { orca: OrcaFrameApi; document: Document }): void {
  const surface = createSurface({ kind: 'panel', orca, document, choose: selectSpace })
  const shown = createShownSpace(surface)
  const needsYou = createNeedsYou((spaceId) => {
    surface.show(spaceId)
    // The row has gone, and its button with it: the focus goes to what was asked for.
    if (needsYou.element.hidden) shown.focus()
  })
  const computers = createComputers((spaceId) => surface.show(spaceId))

  function render(): void {
    const { snapshot, lost } = surface.store
    const space = surface.space
    needsYou.update(snapshot ? needsYouModel(snapshot.spaces, space?.id ?? null) : null)
    shown.update(shownModel({ snapshot, lost, space }), space)
    computers.update(snapshot ? computersModel(snapshot, space) : null)
  }

  // Slice 4 adds, around the list: the limit lists, logs (in place of the list), the removed
  // workspace question in its row, and below it the left-over computers and New computer.
  // The live regions are outside what gets hidden, or their first words go unheard. The lease's come
  // first and the row's last.
  document.body.append(
    el('main', { class: 'pk-panel' }, ...shown.announcers, needsYou.element, shown.element, computers.element, needsYou.live)
  )
  surface.onChange(render)
  render()
}
