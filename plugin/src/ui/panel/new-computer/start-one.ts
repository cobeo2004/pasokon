// Start one: the focused workspace's own computer, on Docker.

import type { Failure, Result } from '../../../protocol.ts'
import { errorText, fail } from '../../core/result.ts'
import { el, setText } from '../../view/elements/el.ts'
import type { Surface } from '../../view/surface/surface.ts'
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
    onStarted: (spaceId: string, workspaceId: string) => void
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
    run: () => void (model && press(model.workspace))
  })
  const refused = el('p', { class: 'pk-error pk-refused' })
  const element = el('div', { class: 'pk-start-one', hidden: true }, button, refused)

  /** Asks for the workspace's computer. Why it was refused is for the caller to say. */
  async function ask(workspace: StartOne['workspace']): Promise<Result<{ spaceId: string }>> {
    if (pending.has(workspace.id)) return fail('space_busy', errorText('space_busy'))
    const came = onAsk?.()
    pending.add(workspace.id)
    failed.delete(workspace.id)
    update()
    const result = await answered(
      surface.request('space.create', { name: workspace.name, workspaceId: workspace.id, source: { kind: 'docker' } })
    )
    pending.delete(workspace.id)
    if (result.ok) {
      onStarted(result.value.spaceId, workspace.id)
      came?.(result.value.spaceId)
    }
    update()
    return result
  }

  /** This button's own request: a refusal shows under it, unless it is listed somewhere else. */
  async function press(workspace: StartOne['workspace']): Promise<void> {
    if (pending.has(workspace.id)) return
    const result = await ask(workspace)
    if (result.ok || onRefused(workspace, result.error)) return
    failed.set(workspace.id, result.error.message)
    say(result.error.message)
    update()
  }

  function update(): void {
    const { snapshot, lost } = surface.store
    model = startOneModel({ snapshot, lost, space: surface.space, pending, refused: failed, settling: surface.settling })
    element.hidden = !model
    if (!model) return
    setText(button, model.label)
    turnOff(button, model.disabled)
    refused.hidden = !model.refused
    setText(refused, model.refused ?? '')
  }

  return { element, update, ask }
}
