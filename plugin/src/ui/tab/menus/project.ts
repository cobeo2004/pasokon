// The Project menu: the sidebar section's actions from the same model, each item saying its own
// reason, and the question before another workspace takes the place of the one there. The port stays
// in the sidebar.

import type { Space } from '../../../protocol.ts'
import { createConfirm } from '../../view/elements/confirm.ts'
import { createMenu, type MenuItem } from '../../view/elements/menu.ts'
import { projectModel, type ProjectButton, type ProjectModel, type ProjectOp } from '../../view/project/project-model.ts'
import type { Told } from '../../view/project/project-news.ts'
import { createProjectRequests } from '../../view/project/project-requests.ts'
import type { Surface } from '../../view/surface/surface.ts'
import { LOST_CONTACT, NOT_READY_WHY } from '../../view/words.ts'

const WORKING = 'Working…'
const IN_THE_SIDEBAR = 'Open pasokon in the sidebar to see the output.'

export function createProjectMenu(
  surface: Surface,
  {
    rest,
    onAsk,
    starting,
    changed,
    tell
  }: {
    /** Puts the focus on the name of the computer on show, as a question withdrawn by itself does. */
    rest: () => void
    /** A question is about to be asked here, so any other one goes. */
    onAsk: () => void
    /** An item was pressed, so what was said before is old. */
    starting: (spaceId: string) => void
    changed: () => void
    tell: (spaceId: string, told: Told) => void
  }
) {
  const menu = createMenu({ label: 'Project' })
  const confirm = createConfirm()
  const requests = createProjectRequests(surface, { changed, tell })

  /** The computer on show, and what the items were last made from. */
  let space: Space | null = null
  let model: ProjectModel | null = null
  /** What the question on show asks about. */
  let asking: string | null = null

  const keyOf = ({ workspaceId, question }: ProjectButton) => `${space?.id}:${workspaceId}:${question?.question}`

  /** What a question would ask about now, or null where none can. */
  function questionNow(): string | null {
    const sync = model?.buttons.find((button) => button.op === 'sync')
    const can = sync && !sync.off && sync.question && requests.pending(space!.id) === null
    return can ? keyOf(sync) : null
  }

  function press(button: ProjectButton): void {
    const on = space
    if (!on || button.off) return
    starting(on.id)
    // Opening the menu took the focus off the picture: typing goes on where it was.
    if (surface.controlling) surface.canvas.focus({ preventScroll: true })
    if (!button.question) return void requests.run(on, button)
    onAsk()
    confirm.ask(
      {
        ...button.question,
        opener: menu.button,
        onAnswer: (yes) => {
          asking = null
          if (yes) void requests.run(on, button)
        }
      },
      rest
    )
    asking = keyOf(button)
  }

  /** `working` is why every item is off while a request is on its way, or null. */
  function itemsOf(found: ProjectModel, working: string | null): MenuItem[] {
    const item = (button: ProjectButton, label = button.label, detail: string | null = null): MenuItem => ({
      // Another workspace is another item, so a press that began on the first never runs the second.
      id: `project-${button.op}-${button.workspaceId ?? ''}`,
      label,
      detail,
      disabled: working ?? (button.off ? (button.why ?? NOT_READY_WHY) : null),
      run: () => press(button)
    })
    const details: Partial<Record<ProjectOp, string | null>> = { sync: found.synced, cancel: found.doing, stop: found.doing }
    const items = found.buttons.map((button) => item(button, button.label, details[button.op]))
    if (found.mistakenSetup) items.splice(1, 0, item(found.mistakenSetup))
    const { failure } = found
    if (failure) {
      const label = `${failure.dismiss.label}: ${failure.message}`
      items.push(item(failure.dismiss, label, failure.output ? IN_THE_SIDEBAR : null))
    }
    return items
  }

  function modelOf(of: Space): ProjectModel | null {
    const { snapshot, lost } = surface.store
    if (!snapshot) return null
    return projectModel({
      space: of,
      focused: snapshot.focused,
      lost,
      ready: surface.ready,
      settling: surface.settling,
      // An item keeps its own label while a request is on its way: Working… under each says the rest.
      pending: null,
      locale: surface.locale,
      now: Date.now()
    })
  }

  return {
    menu,
    question: confirm.element,
    cancelQuestion: (): void => confirm.cancel(),
    /** The items for the computer on show, or none. Call once for each draw. */
    items(next: Space | null): MenuItem[] {
      space = next
      requests.see(space)
      model = space && modelOf(space)
      if (asking && asking !== questionNow()) confirm.cancel()
      if (!space || !model) return []
      const why = surface.store.lost ? LOST_CONTACT : surface.ready ? WORKING : NOT_READY_WHY
      return itemsOf(model, requests.pending(space.id) === null ? null : why)
    }
  }
}
