// Who has control, with Take Control, Hand Back and its note (ui-plan section 5).

import { LIMITS, type Space } from '../../../protocol.ts'
import { el, setText } from '../elements/el.ts'
import type { Surface } from '../surface.ts'
import {
  CANCEL,
  EXTERNAL_CLOSES,
  HAND_BACK,
  HAND_BACK_TO_AGENT,
  HANDING_BACK,
  heardText,
  leaseText,
  NOTE_LABEL,
  TAKE_CONTROL,
  TAKING,
  waitsUntil
} from '../words.ts'

export type StripButton = { label: string; disabled: boolean }
export type Strip = {
  tone: 'muted' | 'warning' | 'primary'
  text: string
  reason: string | null
  waits: string | null
  take: StripButton | null
  handBack: StripButton | null
}

/** The strip to show, or null: a Space that is down, with only agents involved, has nothing to hand. */
export function stripModel({
  space,
  busy,
  locale,
  noteOpen = false,
  lost = false
}: {
  space: Space | null
  busy: 'taking' | 'handing' | null
  locale: string
  /** The note box is open, so its own button is the one that says it is handing back. */
  noteOpen?: boolean
  /** Contact with pasokon is lost: the strip may be out of date, and a press cannot work. */
  lost?: boolean
}): Strip | null {
  if (!space || (space.status.kind !== 'running' && space.lease.owner === 'agent')) return null
  const { lease } = space
  const button = (label: string, waiting: string, mine: typeof busy): StripButton => ({
    label: busy === mine ? waiting : label,
    disabled: busy !== null || lost
  })
  const asking = lease.owner === 'agent_requested_human' ? lease : null
  return {
    tone: lease.owner === 'human' ? 'primary' : asking ? 'warning' : 'muted',
    text: leaseText(lease),
    reason: asking?.reason ?? null,
    waits: asking ? waitsUntil(asking.expiresAt, locale) : null,
    take: lease.owner === 'human' ? null : button(TAKE_CONTROL, TAKING, 'taking'),
    handBack: lease.owner === 'agent' ? null : button(HAND_BACK, noteOpen ? HAND_BACK : HANDING_BACK, 'handing')
  }
}

/**
 * What to read out now: a request at once (`urgent`), a later change of lease politely, and nothing
 * twice for one epoch. `heard` keeps the last epoch of each Space between calls.
 */
export function announcement(heard: Map<string, number>, space: Space | null): { urgent: boolean; text: string } | null {
  if (!space) return null
  const { lease } = space
  const before = heard.get(space.id)
  if (before === lease.epoch) return null
  heard.set(space.id, lease.epoch)
  if (lease.owner === 'agent_requested_human') return { urgent: true, text: `${leaseText(lease)}. ${lease.reason}` }
  return before === undefined ? null : { urgent: false, text: heardText(lease) }
}

let made = 0

export function createLeaseStrip(surface: Surface) {
  const id = `pk-note-${++made}`
  const polite = el('div', { class: 'pk-sr', 'aria-live': 'polite' })
  const urgent = el('div', { class: 'pk-sr', 'aria-live': 'assertive' })
  const text = el('p', { class: 'pk-strip-text' })
  const reason = el('p', { class: 'pk-strip-reason' })
  const waits = el('p', { class: 'pk-strip-waits' })
  const take = el('button', { type: 'button', class: 'pk-button pk-take' })
  const handBack = el('button', { type: 'button', class: 'pk-button pk-hand-back', 'aria-expanded': 'false' })
  const strip = el(
    'div',
    { class: 'pk-strip' },
    el('div', { class: 'pk-strip-words' }, text, reason, waits),
    el('div', { class: 'pk-actions' }, take, handBack)
  )
  const note = el('textarea', { id, rows: 3, maxLength: LIMITS.maxNoteChars })
  const external = el('p', { class: 'pk-note-external' }, EXTERNAL_CLOSES)
  const noteFailure = el('p', { class: 'pk-error', role: 'alert' })
  const cancel = el('button', { type: 'button', class: 'pk-button' }, CANCEL)
  const send = el('button', { type: 'button', class: 'pk-button pk-button--primary pk-send' })
  const box = el(
    'div',
    { class: 'pk-note', hidden: true },
    el('label', { htmlFor: id }, NOTE_LABEL),
    note,
    external,
    noteFailure,
    el('div', { class: 'pk-actions' }, cancel, send)
  )
  const failure = el('p', { class: 'pk-error', role: 'alert' })
  // The live regions stay in the page while the strip is hidden, or a change would go unheard.
  const element = el('div', { class: 'pk-lease' }, polite, urgent, strip, box, failure)

  const heard = new Map<string, number>()
  /** The lease the note is being written under. */
  let writing: { spaceId: string; epoch: number } | null = null

  function closeNote(): void {
    writing = null
    box.hidden = true
    note.value = ''
  }

  function show(button: HTMLButtonElement, model: StripButton | null): void {
    button.hidden = !model
    setText(button, model?.label ?? '')
    button.setAttribute('aria-disabled', String(model?.disabled ?? false))
  }

  function render(): void {
    const space = surface.space
    const news = announcement(heard, space)
    if (news) setText(news.urgent ? urgent : polite, news.text)
    const { busy, locale, store } = surface
    const model = stripModel({ space, busy, locale, noteOpen: writing !== null, lost: store.lost })
    const moved = writing && (writing.spaceId !== space?.id || writing.epoch !== space.lease.epoch || !model?.handBack)
    const focusLeaves = moved && box.contains(element.ownerDocument.activeElement)
    if (moved) closeNote()

    strip.hidden = !model
    strip.dataset.tone = model?.tone ?? 'muted'
    setText(text, model?.text ?? '')
    reason.hidden = !model?.reason
    setText(reason, model?.reason ?? '')
    waits.hidden = !model?.waits
    setText(waits, model?.waits ?? '')
    show(take, model?.take ?? null)
    take.classList.toggle('pk-button--primary', model?.tone === 'warning') // what a request for help asks for
    show(handBack, model?.handBack ?? null)
    handBack.setAttribute('aria-expanded', String(writing !== null))

    const handing = surface.busy === 'handing'
    setText(send, handing ? HANDING_BACK : HAND_BACK_TO_AGENT)
    send.setAttribute('aria-disabled', String(busy !== null || store.lost))
    external.hidden = !surface.externalOpened
    const why = surface.leaseError ?? ''
    noteFailure.hidden = !writing || !why
    setText(noteFailure, writing ? why : '')
    failure.hidden = Boolean(writing) || !why
    setText(failure, writing ? '' : why)
    if (focusLeaves) take.focus()
  }

  /** A press that cannot work, or would have to wait for another. */
  const blocked = () => surface.busy !== null || surface.store.lost

  async function submit(): Promise<void> {
    if (!writing || blocked()) return
    const result = await surface.handBack(note.value)
    // A failure keeps the note. A stale lease is silent: the next Snapshot says who has control.
    if (result.ok || result.error.code === 'stale_lease') closeNote()
    render()
  }

  take.addEventListener('click', () => {
    if (!blocked()) void surface.takeControl()
  })
  handBack.addEventListener('click', () => {
    const space = surface.space
    if (!space || blocked()) return
    writing = { spaceId: space.id, epoch: space.lease.epoch }
    box.hidden = false
    render()
    note.focus()
  })
  cancel.addEventListener('click', () => {
    closeNote()
    render()
    handBack.focus()
  })
  send.addEventListener('click', () => void submit())
  note.addEventListener('keydown', (event) => {
    if (!event.metaKey || event.key !== 'Enter') return
    event.preventDefault()
    void submit()
  })

  const unsubscribe = surface.onChange(render)
  render()

  return { element, dispose: unsubscribe }
}
