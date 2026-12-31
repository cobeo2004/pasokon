// Left over, when there is anything: re-attach it, stop it, or delete it.

import { createConfirm } from '../../view/elements/confirm.ts'
import { el, setChildren } from '../../view/elements/el.ts'
import type { Surface } from '../../view/surface/surface.ts'
import { confirmText } from '../../view/words.ts'
import { answered } from '../controls/answered.ts'
import { keepingFocus } from '../controls/focus.ts'
import { leftOverModel } from './left-over-model.ts'
import { createOrphanRow } from './orphan-row.ts'

export function createLeftOver(
  surface: Surface,
  {
    onAttach,
    onGone,
    say
  }: {
    /** Called as re-attach is sent; what it answers is told the computer that came. */
    onAttach: () => (spaceId: string) => void
    /** It had the focus, and the last one has gone. */
    onGone: () => void
    say: (text: string) => void
  }
) {
  const heading = el('h2', { class: 'pk-part-heading', tabIndex: -1 }, 'Left over')
  const list = el('ul', { class: 'pk-list' })
  const element = el(
    'section',
    { class: 'pk-part pk-left', hidden: true },
    heading,
    el('p', { class: 'pk-muted' }, "These were started by pasokon but aren't linked to anything."),
    list
  )
  const confirm = createConfirm()
  const rows = new Map<string, ReturnType<typeof createOrphanRow>>()
  const pending = new Set<string>()
  const refused = new Map<string, string>()
  let asking: { id: string; op: 'stop' | 'delete' } | null = null

  async function send(runtimeId: string, op: 'reattach' | 'stop' | 'delete'): Promise<void> {
    const came = op === 'reattach' ? onAttach() : null
    pending.add(runtimeId)
    refused.delete(runtimeId)
    update()
    const result = await answered(surface.request('orphan.run', { runtimeId, op }))
    pending.delete(runtimeId)
    if (!result.ok) {
      refused.set(runtimeId, result.error.message)
      say(result.error.message)
    } else if (result.value.spaceId !== null) came?.(result.value.spaceId)
    update()
  }

  function ask(id: string, op: 'stop' | 'delete', opener: HTMLButtonElement): void {
    const orphan = surface.store.snapshot?.orphans.find((found) => found.runtimeId === id)
    if (!orphan) return
    // The question sits under the row it is about.
    rows.get(id)!.element.append(confirm.element)
    confirm.ask(
      {
        ...(op === 'stop' ? confirmText('stop', { name: orphan.label, backend: orphan.backend }) : confirmText('deleteOrphan')),
        opener,
        onAnswer: (yes) => {
          asking = null
          if (yes) void send(id, op)
        }
      },
      () => heading.focus()
    )
    // Set afterwards: asking first answers any question still open, which clears this.
    asking = { id, op }
  }

  function row(id: string) {
    let found = rows.get(id)
    if (!found) {
      found = createOrphanRow({
        reattach: () => void send(id, 'reattach'),
        stop: (button) => ask(id, 'stop', button),
        remove: (button) => ask(id, 'delete', button)
      })
      rows.set(id, found)
    }
    return found
  }

  function update(): void {
    const { snapshot, lost } = surface.store
    const model = leftOverModel({ snapshot, lost, pending, refused, locale: surface.locale })
    const had = element.contains(surface.document.activeElement)
    keepingFocus(element, heading, () => {
      // Nothing can be asked about what has gone or can no longer be done, or without contact.
      const about = model.find((next) => next.id === asking?.id)
      if (asking && (lost || !about || about.disabled || (asking.op === 'stop' && !about.stop))) confirm.cancel()
      element.hidden = model.length === 0
      setChildren(
        list,
        model.map((next) => {
          const found = row(next.id)
          found.update(next)
          return found.element
        })
      )
      const listed = new Set(model.map((next) => next.id))
      for (const id of rows.keys()) if (!listed.has(id)) rows.delete(id)
    })
    if (had && element.hidden) onGone()
  }

  return { element, update }
}
