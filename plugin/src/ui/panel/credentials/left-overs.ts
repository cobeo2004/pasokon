// Credentials of workspaces that were removed: a line each, with Keep, and Delete after a question.

import { fail } from '../../core/result.ts'
import { createConfirm } from '../../view/elements/confirm.ts'
import { el, setChildren, setText } from '../../view/elements/el.ts'
import type { Surface } from '../../view/surface/surface.ts'
import { UNANSWERED } from '../../view/words.ts'
import { pressButton, turnOff } from '../controls/press-button.ts'
import * as words from './words.ts'

export function createLeftOvers(
  surface: Surface,
  { say, rest, heading, changed, onAsk }: {
    say: (text: string) => void
    /** Gives the view's heading a focus that nothing has. */
    rest: () => void
    heading: HTMLElement
    /** The view is to draw again. */
    changed: () => void
    /** It is about to ask its question, and one at a time is asked. */
    onAsk: () => void
  }
) {
  const element = el('div', { class: 'pk-left-overs', hidden: true })
  const confirm = createConfirm()
  const rows = new Map<string, ReturnType<typeof make>>()
  /** Those we have an answer for, until the Snapshot drops them. */
  const answered = new Set<string>()
  const pending = new Set<string>()
  const failed = new Map<string, string>()
  /** What the question on show is about. */
  let asking: { workspaceId: string; count: number } | null = null

  /** Those that still wait for the person. */
  function waiting() {
    const listed = surface.store.snapshot?.vault?.leftOver ?? []
    for (const id of answered) if (!listed.some((one) => one.workspaceId === id)) answered.delete(id)
    return listed.filter((one) => !answered.has(one.workspaceId))
  }

  function make(workspaceId: string) {
    const target = () => workspaceId
    const text = el('p', { class: 'pk-left-over-text' })
    const keep = pressButton(words.KEEP, { target, run: () => void send(workspaceId, 'keep') })
    const remove = pressButton(words.DELETE_MORE, { target, run: () => ask(workspaceId) })
    const error = el('p', { class: 'pk-error pk-left-over-error', hidden: true })
    const row = el('div', { class: 'pk-left-over' }, text, el('div', { class: 'pk-actions' }, keep, remove), error)
    return { element: row, text, keep, remove, error }
  }

  function ask(workspaceId: string): void {
    const one = waiting().find((found) => found.workspaceId === workspaceId)
    const row = rows.get(workspaceId)
    if (!one || !row || surface.store.lost) return
    failed.delete(workspaceId)
    onAsk()
    row.element.append(confirm.element)
    confirm.ask(
      {
        question: words.leftOverQuestion(one.workspaceName, one.count),
        yes: words.DELETE,
        opener: row.remove,
        onAnswer(yes) {
          asking = null
          if (yes) void send(workspaceId, 'delete')
        }
      },
      () => heading.focus()
    )
    // Set afterwards: asking first answers any question still open, which clears this.
    asking = { workspaceId, count: one.count }
    changed()
  }

  async function send(workspaceId: string, op: 'keep' | 'delete'): Promise<void> {
    if (pending.has(workspaceId) || surface.store.lost) return
    const countOf = () => waiting().find((one) => one.workspaceId === workspaceId)?.count
    const shown = countOf()
    pending.add(workspaceId)
    failed.delete(workspaceId)
    changed()
    const result = await surface
      .request('credential.leftOver', { workspaceId, op }, { still: () => countOf() === shown })
      .catch(() => fail('backend_failed', UNANSWERED))
    pending.delete(workspaceId)
    if (result.ok) answered.add(workspaceId)
    else {
      failed.set(workspaceId, result.error.message)
      say(result.error.message)
    }
    changed()
    if (result.ok) rest()
  }

  return {
    element,
    /** How many questions wait. */
    count: (): number => waiting().length,
    update(): void {
      const shown = waiting()
      const { lost } = surface.store
      // Withdrawn once what it says is not so, or was asked before contact was lost.
      if (asking && (lost || shown.find((one) => one.workspaceId === asking!.workspaceId)?.count !== asking.count)) {
        confirm.cancel()
      }
      for (const [id, row] of rows) {
        if (shown.some((one) => one.workspaceId === id)) continue
        row.element.remove()
        rows.delete(id)
        failed.delete(id)
      }
      const nodes = shown.map(({ workspaceId, workspaceName, count }) => {
        let row = rows.get(workspaceId)
        if (!row) rows.set(workspaceId, (row = make(workspaceId)))
        setText(row.text, words.leftOverText(workspaceName, count))
        turnOff(row.keep, lost || pending.has(workspaceId))
        turnOff(row.remove, lost || pending.has(workspaceId))
        const why = failed.get(workspaceId) ?? ''
        row.error.hidden = !why
        setText(row.error, why)
        return row.element
      })
      setChildren(element, nodes)
      element.hidden = shown.length === 0
    },
    /** Another question is asked, or the form takes the list's place. */
    cancel(): void {
      confirm.cancel()
    },
    /** The view closed. */
    reset(): void {
      confirm.cancel()
      failed.clear()
    }
  }
}
