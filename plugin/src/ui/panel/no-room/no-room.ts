// What to do when a start is refused for the limit or for memory. One list, for the newest refusal.

import type { Failure } from '../../../protocol.ts'
import { createConfirm } from '../../view/elements/confirm.ts'
import { el, setChildren, setText } from '../../view/elements/el.ts'
import type { Surface } from '../../view/surface.ts'
import { confirmText } from '../../view/words.ts'
import { answered } from '../controls/answered.ts'
import { keepingFocus, onShow } from '../controls/focus.ts'
import { pressButton, turnOff } from '../controls/press-button.ts'
import { isRoomError, noRoomModel, overtaken, type Asked, type Refusal } from './no-room-model.ts'
import { createRoomRow } from './room-row.ts'

export function createNoRoom(
  surface: Surface,
  {
    say,
    onClosed
  }: {
    say: (text: string) => void
    /** The list had the focus, and there is nowhere it came from to give it back to. */
    onClosed: () => void
  }
) {
  const heading = el('h2', { class: 'pk-part-heading', tabIndex: -1 })
  const lead = el('p', { class: 'pk-room-lead' })
  const list = el('ul', { class: 'pk-list' })
  const tail = el('p', { class: 'pk-room-tail' })
  const note = el('p', { class: 'pk-room-note' })
  const again: HTMLButtonElement = pressButton('', { target: () => target(), run: () => void repeat() })
  const close = pressButton('Close', { target: () => 'close', run: shut })
  const againRefused = el('p', { class: 'pk-error pk-refused' })
  const confirm = createConfirm()
  const element = el(
    'section',
    { class: 'pk-part pk-room', hidden: true },
    heading,
    lead,
    list,
    tail,
    note,
    el('div', { class: 'pk-actions' }, again, close),
    againRefused
  )

  let refusal: Refusal | null = null
  /** Counts refusals and closes, so the answer to an earlier try says nothing. */
  let turn = 0
  let opener: HTMLElement | null = null
  let repeating = false
  let repeatRefused: string | null = null
  /** The row a question is about. */
  let asking: string | null = null
  const pending = new Set<string>()
  const failures = new Map<string, string>()
  const rows = new Map<string, ReturnType<typeof createRoomRow>>()

  const target = () => {
    if (!refusal || refusal.kind === 'form') return ''
    return refusal.kind === 'run' ? `${refusal.op} ${refusal.spaceId}` : `start-one ${refusal.workspace.id}`
  }

  function reset(): void {
    turn++
    repeating = false
    repeatRefused = null
    confirm.cancel()
  }

  function shut(): void {
    if (!refusal) return
    const inside = element.contains(surface.document.activeElement)
    refusal = null
    reset()
    failures.clear()
    update()
    if (!inside) return
    if (opener && opener !== surface.document.body && opener.isConnected && onShow(opener)) opener.focus()
    else onClosed()
  }

  async function act(spaceId: string, op: 'suspend' | 'stop'): Promise<void> {
    pending.add(spaceId)
    failures.delete(spaceId)
    update()
    const result = await answered(surface.request('space.run', { spaceId, op }))
    pending.delete(spaceId)
    if (!result.ok) {
      failures.set(spaceId, result.error.message)
      say(result.error.message)
    }
    update()
  }

  function press(spaceId: string, button: HTMLButtonElement): void {
    const space = surface.store.snapshot?.spaces.find((found) => found.id === spaceId)
    if (!space) return
    if (button.textContent !== 'Stop…') return void act(spaceId, 'suspend')
    // The question sits under the row it is about.
    rows.get(spaceId)!.element.append(confirm.element)
    confirm.ask({
      ...confirmText('stop', space),
      opener: button,
      onAnswer: (yes) => {
        asking = null
        if (yes) void act(spaceId, 'stop')
      }
    })
    // Set afterwards: asking first answers any question still open, which clears this.
    asking = spaceId
  }

  async function repeat(): Promise<void> {
    const now = refusal
    if (!now || now.kind === 'form') return
    const mine = turn
    repeating = true
    repeatRefused = null
    update()
    if (now.kind === 'start-one') {
      const made = await now.again().catch(() => false)
      if (mine !== turn) return
      repeating = false
      return made ? shut() : update()
    }
    const result = await answered(surface.request('space.run', { spaceId: now.spaceId, op: now.op }))
    if (mine !== turn) return
    repeating = false
    if (result.ok) return shut()
    if (isRoomError(result.error.code)) refusal = { ...now, error: result.error }
    else repeatRefused = result.error.message
    update()
    say(isRoomError(result.error.code) ? heading.textContent! : result.error.message)
  }

  function row(spaceId: string) {
    let found = rows.get(spaceId)
    if (!found) rows.set(spaceId, (found = createRoomRow(spaceId, (button) => press(spaceId, button))))
    return found
  }

  function update(): void {
    const { snapshot, lost } = surface.store
    if (refusal && snapshot && overtaken(refusal, snapshot)) return shut()
    keepingFocus(element, heading, () => {
      element.hidden = !refusal
      if (!refusal || !snapshot) return
      const model = noRoomModel({ refusal, snapshot, lost, pending, failures, repeating, repeatRefused })
      // Nothing can be asked about a computer that has left the list, or without contact.
      const about = model.rows.find((next) => next.id === asking)
      if (asking && (lost || !about || about.act !== 'stop' || pending.has(asking))) confirm.cancel()
      setText(heading, model.heading)
      lead.hidden = !model.lead
      setText(lead, model.lead ?? '')
      setChildren(
        list,
        model.rows.map((next) => {
          const found = row(next.id)
          found.update(next)
          return found.element
        })
      )
      const listed = new Set(model.rows.map((next) => next.id))
      for (const id of rows.keys()) if (!listed.has(id)) rows.delete(id)
      tail.hidden = !model.tail
      setText(tail, model.tail ?? '')
      note.hidden = !model.note
      setText(note, model.note ?? '')
      again.hidden = !model.repeat
      setText(again, model.repeat?.label ?? '')
      turnOff(again, model.repeat?.disabled ?? true)
      againRefused.hidden = !model.repeat?.refused
      setText(againRefused, model.repeat?.refused ?? '')
      turnOff(close, model.close.disabled)
    })
  }

  return {
    element,
    update,
    /**
     * Lists what could make room, if that is why this was refused, and says whether it did. With
     * `focus: false` the focus stays where it is, and the list is announced instead.
     */
    offer(asked: Asked, error: Failure, { focus = true }: { focus?: boolean } = {}): boolean {
      if (!isRoomError(error.code)) return false
      const active = surface.document.activeElement as HTMLElement | null
      if (!refusal || !element.contains(active)) opener = active
      reset()
      refusal = { ...asked, error }
      update()
      if (!refusal) return true
      if (focus) heading.focus()
      else say(heading.textContent!)
      return true
    },
    /** The thing that was refused has been asked for again elsewhere, and accepted. */
    made(kind: 'start-one' | 'form'): void {
      if (refusal?.kind === kind) shut()
    }
  }
}
