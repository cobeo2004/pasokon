// The Project section under the shown computer: what was copied, what runs, what failed, its
// buttons, and the question before another workspace takes the place of the one there.

import type { Space } from '../../../protocol.ts'
import { createConfirm } from '../../view/elements/confirm.ts'
import { el, setChildren, setText } from '../../view/elements/el.ts'
import { guardNewButtons } from '../../view/elements/new-buttons.ts'
import { timerOn } from '../../view/elements/timer.ts'
import { projectModel, type ProjectButton, type ProjectModel, type ProjectOp } from '../../view/project/project-model.ts'
import { createProjectRequests } from '../../view/project/project-requests.ts'
import type { Surface } from '../../view/surface/surface.ts'
import { keepingFocus } from '../controls/focus.ts'
import { pressButton, turnOff } from '../controls/press-button.ts'
import { createFailure } from './failure.ts'
import { portModel } from './port-model.ts'
import { createPort } from './port.ts'

/** How long a button just come into the section takes no press. */
export const SETTLE_MS = 500

export function createProject(
  surface: Surface,
  {
    say,
    rest,
    onOutput
  }: {
    say: (text: string) => void
    /** Puts the focus on the shown computer's name, as the section goes from under it. */
    rest: () => void
    onOutput: (spaceId: string) => void
  }
) {
  const heading = el('h2', { class: 'pk-part-heading', id: 'pk-project-title', tabIndex: -1 }, 'Project')
  const synced = el('p', { class: 'pk-project-synced' })
  const doing = el('p', { class: 'pk-project-doing' })
  const actions = el('div', { class: 'pk-actions pk-project-actions' })
  const confirm = createConfirm()
  const reason = el('p', { class: 'pk-muted pk-project-reason' })
  const refused = el('p', { class: 'pk-error pk-refused pk-project-refused' })
  const about = el('p', { class: 'pk-muted pk-project-about' })

  /** The computer on show, and what the section was last drawn from: null while it is away. */
  let space: Space | null = null
  let model: ProjectModel | null = null
  /** What the question on show asks about. */
  let asking: string | null = null
  const made = new Map<ProjectOp, HTMLButtonElement>()
  const requests = createProjectRequests(surface, { changed: render, tell: (_, { text }) => say(text) })

  /** What a button stands for: a press that began on another computer, workspace, job or failure does nothing. */
  function targetOf(op: ProjectOp | 'output'): string {
    const found = op === 'output' || op === 'dismiss' ? model?.failure?.dismiss : model?.buttons.find((button) => button.op === op)
    return `${space?.id}:${op}:${found?.on ?? ''}`
  }

  /** What a question would ask about now, or null where none can. */
  function questionNow(): string | null {
    const sync = model?.buttons.find((button) => button.op === 'sync')
    return sync && !sync.off && sync.question ? `${targetOf('sync')}:${sync.question.question}` : null
  }

  function send(found: ProjectButton): void {
    if (space) void requests.run(space, found)
  }

  const failure = createFailure({
    target: targetOf,
    onOutput: () => {
      requests.forgetRefusal()
      render()
      if (space) onOutput(space.id)
    },
    onDismiss: () => model?.failure && send(model.failure.dismiss)
  })

  const port = createPort({
    send: (to) => {
      if (space) void requests.port(space, to)
    },
    forget: () => {
      requests.forgetRefusal()
      render()
    }
  })

  const element = el(
    'section',
    { class: 'pk-part pk-project', hidden: true, 'aria-labelledby': heading.id },
    heading,
    synced,
    doing,
    failure.element,
    actions,
    confirm.element,
    reason,
    refused,
    about,
    port.element
  )
  const look = guardNewButtons(element, timerOn(surface.document.defaultView!), SETTLE_MS)

  function press(op: ProjectOp, opener: HTMLButtonElement): void {
    const found = model?.buttons.find((button) => button.op === op)
    if (!found || found.off) return
    if (!found.question) return send(found)
    requests.forgetRefusal()
    confirm.ask(
      {
        ...found.question,
        opener,
        onAnswer: (yes) => {
          asking = null
          // Back on show before the focus returns to what asked.
          actions.hidden = false
          look(space?.id ?? null)
          if (yes) send(found)
        }
      },
      () => (model ? heading.focus() : rest())
    )
    asking = questionNow()
    render()
  }

  function button({ op, label, off }: ProjectButton): HTMLButtonElement {
    let node = made.get(op)
    if (!node) {
      const next: HTMLButtonElement = pressButton(label, { target: () => targetOf(op), run: () => press(op, next) })
      made.set(op, (node = next))
    }
    setText(node, label)
    turnOff(node, off)
    return node
  }

  function drawPort(): void {
    const id = space?.id ?? null
    const found =
      model &&
      portModel({
        space: space!,
        lost: surface.store.lost,
        ready: surface.ready,
        pending: requests.pendingPort(space!.id)
      })
    port.update(id, found, id === null ? null : requests.portRefusal(id))
  }

  function draw(): void {
    element.hidden = !model
    drawPort()
    if (!model) return
    setText(synced, model.synced)
    doing.hidden = !model.doing
    setText(doing, model.doing ?? '')
    failure.update(model.failure, model.mistake)
    setChildren(actions, model.buttons.map(button))
    actions.hidden = confirm.open
    reason.hidden = !model.reason
    setText(reason, model.reason ?? '')
    const why = requests.refusal(space!.id)
    refused.hidden = !why
    setText(refused, why ?? '')
    setText(about, model.about)
  }

  function render(): void {
    requests.see(space)
    const { snapshot, lost } = surface.store
    model =
      snapshot && space?.status.kind === 'running'
        ? projectModel({
            space,
            focused: snapshot.focused,
            lost,
            ready: surface.ready,
            settling: surface.settling,
            pending: requests.pending(space.id),
            locale: surface.locale,
            now: Date.now()
          })
        : null
    // Its question goes first, while the focus can still be placed.
    if (asking && asking !== questionNow()) confirm.cancel()
    const had = element.contains(surface.document.activeElement)
    keepingFocus(element, heading, draw)
    if (had && !model) rest()
    look(space?.id ?? null)
  }

  return {
    element,
    /** The computer on show, or null while none is. */
    update(next: Space | null): void {
      space = next
      render()
    }
  }
}
