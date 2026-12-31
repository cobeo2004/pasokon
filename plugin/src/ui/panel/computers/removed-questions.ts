// Puts each removed-workspace question in its computer's row, and answers it only when pressed.

import { createConfirm } from '../../view/elements/confirm.ts'
import { el, setText } from '../../view/elements/el.ts'
import type { Surface } from '../../view/surface/surface.ts'
import { confirmText } from '../../view/words.ts'
import { answered } from '../controls/answered.ts'
import { pressButton, turnOff } from '../controls/press-button.ts'
import { removedModel, type RemovedQuestion } from './removed-model.ts'

export function createRemovedQuestions(
  surface: Surface,
  {
    rowOf,
    say,
    rest
  }: {
    /** The list's row for a computer, its button first. */
    rowOf: (spaceId: string) => HTMLElement | null
    say: (text: string) => void
    /** Puts the focus on the list's heading, as a question withdrawn by itself does. */
    rest: () => void
  }
) {
  const confirm = createConfirm()
  const made = new Map<string, ReturnType<typeof create>>()
  const pending = new Set<string>()
  const refused = new Map<string, string>()
  /** The computer whose deletion is being asked about. */
  let asking: string | null = null

  async function send(spaceId: string, op: 'keep' | 'delete'): Promise<void> {
    pending.add(spaceId)
    refused.delete(spaceId)
    update()
    const result = await answered(surface.request('space.run', { spaceId, op }))
    pending.delete(spaceId)
    if (!result.ok) {
      refused.set(spaceId, result.error.message)
      say(result.error.message)
    }
    update()
  }

  function ask(spaceId: string): void {
    const space = surface.store.snapshot?.spaces.find((found) => found.id === spaceId)
    const question = made.get(spaceId)
    if (!space || !question) return
    question.element.append(confirm.element)
    confirm.ask(
      {
        ...confirmText('delete', space),
        opener: question.remove,
        onAnswer: (yes) => {
          asking = null
          if (yes) void send(spaceId, 'delete')
        }
      },
      rest
    )
    // Set afterwards: asking first answers any question still open, which clears this.
    asking = spaceId
  }

  function create(spaceId: string) {
    const id = `pk-removed-${spaceId}`
    const text = el('p', { class: 'pk-removed-text', id })
    let key = ''
    const keep = pressButton('Keep', { target: () => key, run: () => void send(spaceId, 'keep') })
    const remove = pressButton('', { target: () => key, run: () => ask(spaceId) })
    for (const button of [keep, remove]) button.setAttribute('aria-describedby', id)
    const failure = el('p', { class: 'pk-error pk-refused' })
    const element = el('div', { class: 'pk-removed' }, text, el('div', { class: 'pk-actions' }, keep, remove), failure)
    function show(model: RemovedQuestion): void {
      key = model.key
      setText(text, model.text)
      setText(remove, model.remove)
      turnOff(keep, model.disabled)
      turnOff(remove, model.disabled)
      failure.hidden = !model.refused
      setText(failure, model.refused ?? '')
    }
    return { element, remove, show }
  }

  function drop(spaceId: string): void {
    const question = made.get(spaceId)!
    // First, and a question that had the focus places it itself.
    if (asking === spaceId) confirm.cancel()
    const had = question.element.contains(surface.document.activeElement)
    question.element.remove()
    made.delete(spaceId)
    refused.delete(spaceId)
    // The row stays, and takes the focus its question had.
    if (had) (rowOf(spaceId)?.children[0] as HTMLElement | undefined)?.focus({ preventScroll: true })
  }

  function update(): void {
    const { snapshot, lost } = surface.store
    const wanted = new Map<string, RemovedQuestion>()
    for (const space of snapshot?.spaces ?? []) {
      const model = removedModel({ space, lost, pending, refused })
      if (model) wanted.set(space.id, model)
    }
    for (const spaceId of [...made.keys()]) if (!wanted.has(spaceId)) drop(spaceId)
    if (asking && wanted.get(asking)?.disabled !== false) confirm.cancel()
    for (const [spaceId, model] of wanted) {
      const row = rowOf(spaceId)
      if (!row) continue
      let question = made.get(spaceId)
      if (!question) made.set(spaceId, (question = create(spaceId)))
      if (question.element.parentElement !== row) row.append(question.element)
      question.show(model)
    }
  }

  return { update }
}
