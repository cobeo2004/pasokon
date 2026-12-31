// Who has control, with Take Control, Hand Back and its note (ui-plan section 5).

import { LIMITS } from '../../../protocol.ts'
import { el, setText } from '../elements/el.ts'
import { onPress } from '../elements/press.ts'
import type { Surface } from '../surface/surface.ts'
import { CANCEL, EXTERNAL_CLOSES, HAND_BACK_TO_AGENT, HANDING_BACK, NOTE_LABEL } from '../words.ts'
import { announcement, stripModel, type StripButton } from './lease-model.ts'

let made = 0

export function createLeaseStrip(surface: Surface) {
  const id = `pk-note-${++made}`
  const polite = el('div', { class: 'pk-sr', 'aria-live': 'polite' })
  const urgent = el('div', { class: 'pk-sr', 'aria-live': 'assertive' })
  // Takes the focus of a note that closed other than by Cancel: a space or Enter on it presses nothing.
  const text = el('p', { class: 'pk-strip-text', tabIndex: -1 })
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
  /** The Space whose words the live regions hold. */
  let saidOf: string | null = null
  /** The lease the note is being written under. */
  let writing: { spaceId: string; epoch: number } | null = null
  /** The Enter that opened the note may still be down: it has not been let go. */
  let heldOver = false
  /** Whether the line about lost typing was up at the last render. */
  let saidLost = false
  /** The note closed with the focus in it, and the next render has to place it. */
  let focusLeaves = false

  function closeNote(): void {
    focusLeaves ||= box.contains(element.ownerDocument.activeElement)
    writing = null
    box.hidden = true
    note.value = ''
  }

  function show(button: HTMLButtonElement, model: StripButton | null): void {
    button.hidden = !model
    setText(button, model?.label ?? '')
    button.setAttribute('aria-disabled', String(model?.disabled ?? false))
  }

  /**
   * Shows why something failed, and brings it into view where it is new or `covered` again: on a short
   * tab it would come up behind the strip's buttons. Only with the person at the strip, or what they
   * are at elsewhere would be scrolled away.
   */
  function sayWhy(line: HTMLElement, words: string, covered: boolean): void {
    const news = line.hidden
    line.hidden = !words
    setText(line, words)
    // Scrolled once the other lines are drawn, as they take their height from this one.
    if (words && (news || covered) && element.contains(element.ownerDocument.activeElement))
      queueMicrotask(() => line.scrollIntoView({ block: 'nearest' }))
  }

  function render(): void {
    const space = surface.space
    // Words about one Space must not be left to be found under another, or under none.
    if (saidOf !== (space?.id ?? null)) {
      saidOf = space?.id ?? null
      polite.replaceChildren()
      urgent.replaceChildren()
    }
    const news = announcement(heard, space)
    if (news) {
      // What was said before is no longer so, wherever it was said.
      ;(news.urgent ? polite : urgent).replaceChildren()
      // Always a new text node, or the same words asked a second time are not spoken.
      ;(news.urgent ? urgent : polite).replaceChildren(news.text)
    }
    const { busy, locale, store } = surface
    const model = stripModel({ space, busy, locale, noteOpen: writing !== null, lost: store.lost, ready: surface.ready })
    const moved = writing && (writing.spaceId !== space?.id || writing.epoch !== space.lease.epoch || !model?.handBack)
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
    // The line about lost typing, which the picture draws, takes its height from the strip.
    const typingLost = surface.inputError !== null
    const covered = typingLost && !saidLost
    saidLost = typingLost
    sayWhy(noteFailure, writing ? why : '', covered)
    sayWhy(failure, writing ? '' : why, covered)
    // Never on to a button: the person may still be typing, after Command+Enter too. With the strip
    // hidden, nothing moves.
    if (focusLeaves && !strip.hidden) text.focus()
    focusLeaves = false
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

  const shown = () => surface.space?.id ?? null
  /** A hand back is of one lease, so a press held while it moves does nothing. */
  const leaseOf = (of: { spaceId: string; epoch: number }) => `${of.spaceId}:${of.epoch}`

  onPress(take, shown, () => {
    if (!blocked() && surface.ready) void surface.takeControl()
  })
  const lease = () => surface.space && leaseOf({ spaceId: surface.space.id, epoch: surface.space.lease.epoch })
  onPress(handBack, lease, () => {
    const space = surface.space
    if (!space || blocked()) return
    writing = { spaceId: space.id, epoch: space.lease.epoch }
    heldOver = true
    box.hidden = false
    render()
    note.focus()
    // Focusing leaves a box that is partly out of view where it is, here behind the note's buttons.
    // Once the other lines are drawn, as they can move it.
    queueMicrotask(() => note.scrollIntoView({ block: 'nearest' }))
  })
  cancel.addEventListener('click', () => {
    handBack.focus() // the person's own press, so on to Hand Back: out of the note before it closes
    closeNote()
    render()
  })
  onPress(send, () => writing && leaseOf(writing), () => void submit())
  // Held on, the Enter that opened the note would fill it with blank lines, or with Command send it.
  note.addEventListener('keydown', (event) => {
    if (event.key !== 'Enter') return
    if (event.repeat && heldOver) return event.preventDefault()
    heldOver = false
    if (!event.metaKey) return
    event.preventDefault()
    void submit()
  })
  note.addEventListener('keyup', (event) => {
    if (event.key === 'Enter') heldOver = false
  })

  const unsubscribe = surface.onChange(render)
  render()

  // A surface that hides what is around the strip places `announcers` outside it, where they can be heard.
  // `words` is where a key does nothing: the focus may stay there when the computer changes.
  return { element, words: text, announcers: [polite, urgent], dispose: unsubscribe }
}
