// What to do when a start is refused for the limit or for memory. One list, for the newest refusal.

import type { Failure } from '../../../protocol.ts'
import { answered } from '../../core/result.ts'
import { createConfirm } from '../../view/elements/confirm.ts'
import { el, setChildren, setText } from '../../view/elements/el.ts'
import type { Surface } from '../../view/surface/surface.ts'
import { confirmText } from '../../view/words.ts'
import { focusBack, keepingFocus, typing, type Opened } from '../controls/focus.ts'
import { pressButton, turnOff } from '../controls/press-button.ts'
import { isRoomError, noRoomModel, offeredOp, overtaken, type Asked, type Refusal } from './no-room-model.ts'
import { createRoomRow } from './room-row.ts'

export function createNoRoom(
  surface: Surface,
  {
    say,
    onClosed
  }: {
    say: (text: string) => void
    /** It closed with the focus in it, by itself or by Close, and nothing is to get it back. */
    onClosed: () => void
  }
) {
  const heading = el('h2', { class: 'pk-part-heading', tabIndex: -1 })
  const lead = el('p', { class: 'pk-room-lead' })
  const list = el('ul', { class: 'pk-list' })
  const tail = el('p', { class: 'pk-room-tail' })
  const note = el('p', { class: 'pk-room-note' })
  const again: HTMLButtonElement = pressButton('', { target: () => target(), run: () => tryAgain() })
  const close = pressButton('Close', { target: () => 'close', run: () => shut(true) })
  const againRefused = el('p', { class: 'pk-error pk-refused' })
  const confirm = createConfirm()
  /** Where a question withdrawn by itself leaves the focus: its button may act differently by now. */
  const rest = () => heading.focus()
  /** Where the question about trying again sits. */
  const asked = el('div')
  const element = el(
    'section',
    { class: 'pk-part pk-room', hidden: true },
    heading,
    lead,
    list,
    tail,
    note,
    el('div', { class: 'pk-actions' }, again, close),
    asked,
    againRefused
  )

  let refusal: Refusal | null = null
  /** Counts refusals and closes, so the answer to an earlier try says nothing. */
  let turn = 0
  let closes = 0
  let opened: Opened = { opener: null, shown: null }
  let repeating = false
  let repeatRefused: string | null = null
  /** The row a question is about. */
  let asking: string | null = null
  /** True while Reset asks before it is tried again. */
  let askingAgain = false
  /** True once the refused computer has been seen not running. */
  let down = false
  const pending = new Set<string>()
  const failures = new Map<string, string>()
  const rows = new Map<string, ReturnType<typeof createRoomRow>>()

  const computer = (spaceId: string) => surface.store.snapshot?.spaces.find((found) => found.id === spaceId)
  const offered = ({ spaceId, op }: Extract<Refusal, { kind: 'run' }>) => offeredOp(op, computer(spaceId)?.status.kind)

  const target = () => {
    if (!refusal || refusal.kind === 'form') return ''
    return refusal.kind === 'run' ? `${offered(refusal)} ${refusal.spaceId}` : `start-one ${refusal.workspace.id}`
  }

  function reset(): void {
    turn++
    repeating = false
    repeatRefused = null
    confirm.cancel()
  }

  /** `pressed`: the person closed it, with Close. */
  function shut(pressed = false): void {
    if (!refusal) return
    const inside = element.contains(surface.document.activeElement)
    refusal = null
    closes++
    reset()
    failures.clear()
    update()
    if (!inside) return
    if (!focusBack(opened, { pressed, shown: surface.space?.id ?? null, body: surface.document.body })) onClosed()
  }

  async function act(spaceId: string, op: 'suspend' | 'stop'): Promise<void> {
    const since = closes
    pending.add(spaceId)
    failures.delete(spaceId)
    update()
    const result = await answered(surface.request('space.run', { spaceId, op }))
    pending.delete(spaceId)
    if (!result.ok) {
      // A list closed since had the row it was about, and the next one starts without it.
      if (since === closes) failures.set(spaceId, result.error.message)
      say(result.error.message)
    }
    update()
  }

  function press(spaceId: string, op: 'suspend' | 'stop', button: HTMLButtonElement): void {
    const space = computer(spaceId)
    if (!space) return
    if (op === 'suspend') return void act(spaceId, op)
    // The question sits under the row it is about.
    rows.get(spaceId)!.element.append(confirm.element)
    confirm.ask(
      {
        ...confirmText('stop', space),
        opener: button,
        onAnswer: (yes) => {
          asking = null
          if (yes) void act(spaceId, 'stop')
        }
      },
      rest
    )
    // Set afterwards: asking first answers any question still open, which clears this.
    asking = spaceId
  }

  /** Reset erases the computer, so it is asked about again. */
  function tryAgain(): void {
    if (refusal?.kind !== 'run' || refusal.op !== 'reset') return void repeat()
    const space = computer(refusal.spaceId)
    if (!space) return
    asked.append(confirm.element)
    confirm.ask(
      {
        ...confirmText('reset', space),
        opener: again,
        onAnswer: (yes) => {
          askingAgain = false
          if (yes) void repeat()
        }
      },
      rest
    )
    // Set afterwards: asking first answers any question still open, which clears this.
    askingAgain = true
  }

  async function repeat(): Promise<void> {
    const now = refusal
    if (!now || now.kind === 'form') return
    const mine = turn
    repeating = true
    repeatRefused = null
    update()
    const result = await (now.kind === 'start-one'
      ? now.again()
      : answered(surface.request('space.run', { spaceId: now.spaceId, op: offered(now) })))
    // The list has been closed or replaced since: a failure is only heard.
    if (mine !== turn) return void (result.ok || say(result.error.message))
    repeating = false
    if (result.ok) return shut()
    if (isRoomError(result.error.code)) refusal = { ...now, error: result.error }
    else repeatRefused = result.error.message
    update()
    say(isRoomError(result.error.code) ? heading.textContent! : result.error.message)
  }

  function row(spaceId: string) {
    let found = rows.get(spaceId)
    if (!found) rows.set(spaceId, (found = createRoomRow(spaceId, (op, button) => press(spaceId, op, button), rest)))
    return found
  }

  function update(): void {
    const { snapshot, lost } = surface.store
    if (refusal?.kind === 'run') {
      const status = computer(refusal.spaceId)?.status.kind
      if (status && status !== 'running') down = true
    }
    if (refusal && snapshot && overtaken(refusal, snapshot, down)) return shut()
    keepingFocus(element, heading, () => {
      element.hidden = !refusal
      if (!refusal || !snapshot) return
      const model = noRoomModel({ refusal, snapshot, lost, pending, failures, repeating, repeatRefused })
      // Nothing can be asked about a computer that has left the list, or without contact.
      const about = model.rows.find((next) => next.id === asking)
      if (asking && (lost || !about || about.act !== 'stop' || pending.has(asking))) confirm.cancel()
      // Nor can Reset be asked about while it cannot be tried.
      if (askingAgain && model.repeat?.disabled !== false) confirm.cancel()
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
     * `focus: false`, or while the person types, the focus stays where it is and the list is
     * announced instead. `form` is the one refused, whose fields are where its answer is awaited.
     */
    offer(what: Asked, error: Failure, { focus = true, form }: { focus?: boolean; form?: Element } = {}): boolean {
      if (!isRoomError(error.code)) return false
      const active = surface.document.activeElement as HTMLElement | null
      const ofNoComputer = Boolean(form?.contains(active)) // the refused form belongs to none
      if (!refusal || !element.contains(active)) opened = { opener: active, shown: surface.space?.id ?? null, ofNoComputer }
      reset()
      down = false
      refusal = { ...what, error }
      update()
      if (!refusal) return true
      if (focus && !typing(active, form)) heading.focus()
      else say(heading.textContent!)
      return true
    },
    /** The thing that was refused has been asked for again elsewhere, and accepted. */
    made(kind: 'start-one' | 'form', workspaceId?: string): void {
      if (refusal?.kind !== kind || (refusal.kind === 'start-one' && refusal.workspace.id !== workspaceId)) return
      shut()
    }
  }
}
