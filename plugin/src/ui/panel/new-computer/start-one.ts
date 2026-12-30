// Start one: the focused workspace's own computer, on Docker.

import type { Failure } from '../../../protocol.ts'
import { el, setText } from '../../view/elements/el.ts'
import type { Surface } from '../../view/surface.ts'
import { answered } from '../controls/answered.ts'
import { pressButton, turnOff } from '../controls/press-button.ts'
import { startOneModel, type StartOne } from './start-one-model.ts'

export function createStartOne(
  surface: Surface,
  {
    onStarted,
    onAsk,
    onRefused,
    say
  }: {
    onStarted: (spaceId: string) => void
    /** Called as it is sent; what it answers is told the computer that came. */
    onAsk?: () => (spaceId: string) => void
    /** True when the refusal is shown somewhere else. */
    onRefused: (workspace: StartOne['workspace'], error: Failure) => boolean
    say: (text: string) => void
  }
) {
  let model: StartOne | null = null
  const pending = new Set<string>()
  const failed = new Map<string, string>()
  const button = pressButton('Start one', {
    target: () => model?.workspace.id ?? '',
    run: () => void (model && start(model.workspace))
  })
  const refused = el('p', { class: 'pk-error pk-refused' })
  const element = el('div', { class: 'pk-start-one', hidden: true }, button, refused)

  /** Asks for the workspace's computer, and answers whether it is on its way. */
  async function start(workspace: StartOne['workspace']): Promise<boolean> {
    if (pending.has(workspace.id)) return false
    const came = onAsk?.()
    pending.add(workspace.id)
    failed.delete(workspace.id)
    update()
    const result = await answered(
      surface.request('space.create', { name: workspace.name, workspaceId: workspace.id, source: { kind: 'docker' } })
    )
    pending.delete(workspace.id)
    if (result.ok) {
      onStarted(result.value.spaceId)
      came?.(result.value.spaceId)
    } else if (!onRefused(workspace, result.error)) {
      failed.set(workspace.id, result.error.message)
      say(result.error.message)
    }
    update()
    return result.ok
  }

  function update(): void {
    const { snapshot, lost } = surface.store
    model = startOneModel({ snapshot, lost, space: surface.space, pending, refused: failed })
    element.hidden = !model
    if (!model) return
    setText(button, model.label)
    turnOff(button, model.disabled)
    refused.hidden = !model.refused
    setText(refused, model.refused ?? '')
  }

  return { element, update, start }
}
