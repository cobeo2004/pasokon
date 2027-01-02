// The card of the approval on show, one for both pages: it answers, says aloud what came, and keeps
// its buttons from a press that was meant for something else. It never takes the focus by itself.

import type { Surface } from '../surface/surface.ts'
import { fail } from '../../core/result.ts'
import { guardNewButtons, whereIs } from '../elements/new-buttons.ts'
import { onShow } from '../elements/on-show.ts'
import { onPress } from '../elements/press.ts'
import { timerOn } from '../elements/timer.ts'
import { UNANSWERED } from '../words.ts'
import { approvalCard, type Answer, type ApprovalCard } from './approval-model.ts'
import { createApprovalParts } from './approval-parts.ts'
import { answered, look, newTrack, over, waiting, type Track } from './approval-track.ts'

/** How long a button that has just come, or moved, or been turned on takes no press. */
export const FIRST_MS = 1_000
/** How far a hand moves between the two clicks of a double-click. */
const NEAR_PX = 8

/** Why the last answer to the approval `id` failed. */
type Refusal = { id: string; text: string } | null

export function createApproval(
  surface: Surface,
  { say, rest, show, now = () => Date.now() }: {
    /** The page's polite live region. */
    say: (text: string) => void
    /** Where the focus goes when the card had it and no other card takes it. */
    rest: () => void
    /** The sidebar's: shows a computer. Without it the card has no button for that. */
    show?: (spaceId: string) => void
    now?: () => number
  }
) {
  const parts = createApprovalParts()
  const { element } = parts
  const view = surface.document.defaultView!
  const setTimer = timerOn(view)
  let track = newTrack()
  let card: ApprovalCard | null = null
  /** The approval whose answer is on its way. */
  let answering: { id: string; answer: Answer } | null = null
  /** The `key` of the card whose whole text was asked for. */
  let whole: string | null = null
  let refusal: Refusal = null
  let behind = false
  let cancelEnded: (() => void) | undefined
  /** What has been said aloud. */
  const spoken = new Set<string>()
  let saidEnd: Track['ended'] = null
  let saidRefusal: Refusal = null

  /** Names all that lays the card out, so that a change of any of it makes every button new. */
  let layout = ''
  const guard = guardNewButtons(element, setTimer, FIRST_MS, (button) => `${whereIs(button)} ${button.getAttribute('aria-disabled')}`)
  const measure = () => guard(layout)
  // Anything on the page may move the card or uncover it, not only a draw of its own.
  const observer = new view.MutationObserver(() => card && measure())
  observer.observe(surface.document.body, { childList: true, subtree: true, attributes: true, characterData: true })
  view.addEventListener('resize', measure)
  // Scrolling moves a button under a pointer and changes nothing an observer sees.
  view.addEventListener('scroll', measure, { capture: true, passive: true })

  /** The last click on the card: the next one there may be its double-click, and the card gone by then. */
  let clicked: { x: number; y: number; until: number } | null = null
  // A press that is the second click of a double-click was meant for what the first one hit.
  element.addEventListener(
    'click',
    (event) => {
      if (event.detail === 1) clicked = { x: event.clientX, y: event.clientY, until: now() + FIRST_MS }
      if (event.detail <= 1) return
      event.preventDefault()
      event.stopPropagation()
    },
    true
  )
  /** Keeps that second click from what stood behind the card: the picture takes control by a press. */
  function second(event: MouseEvent): void {
    if (!clicked || element.contains(event.target as Node)) return
    if (now() >= clicked.until || Math.hypot(event.clientX - clicked.x, event.clientY - clicked.y) > NEAR_PX) return
    event.preventDefault()
    event.stopPropagation()
  }
  const PRESSES = ['pointerdown', 'mousedown', 'click'] as const
  for (const press of PRESSES) view.addEventListener(press, second, true)

  /** A press acts only on what it began on: this approval, with this whole text. */
  function press(button: HTMLButtonElement, what: string, run: () => void): void {
    const target = () => (card && button.getAttribute('aria-disabled') !== 'true' ? `${card.key} ${what}` : null)
    onPress(button, target, run)
  }
  for (const answer of ['deny', 'once', 'session'] as const) press(parts.answers[answer], answer, () => void send(answer))
  press(parts.showAll, 'all', () => {
    whole = card!.key
    draw()
  })
  press(parts.showComputer, 'show', () => show!(card!.spaceId))

  async function send(answer: Answer): Promise<void> {
    const approval = track.on
    if (!approval || answering) return
    answering = { id: approval.id, answer }
    refusal = null
    draw()
    const result = await surface
      .request('credential.answer', { approvalId: approval.id, answer })
      .catch(() => fail('backend_failed', UNANSWERED))
    answering = null
    if (result.ok) track = answered(track, approval.id)
    else if (result.error.code === 'approval_ended') track = over(track, approval, surface.store.snapshot, now())
    else refusal = { id: approval.id, text: result.error.message }
    update()
  }

  function announce(): void {
    const lines: string[] = []
    if (track.ended && track.ended !== saidEnd) lines.push(track.ended.line)
    saidEnd = track.ended
    if (refusal && refusal !== saidRefusal && refusal.id === card?.id) lines.push(refusal.text)
    saidRefusal = refusal
    if (card && !spoken.has(card.id)) {
      spoken.add(card.id)
      lines.push(card.said)
    }
    // In one, or a live region says only the last.
    if (lines.length > 0) say(lines.join(' '))
  }

  function draw(): void {
    const { snapshot, lost } = surface.store
    const approval = track.on
    const queue = waiting(snapshot, track.answered)
    const total = queue.length + (approval && !queue.some((one) => one.id === approval.id) ? 1 : 0)
    const active = surface.document.activeElement as HTMLElement | null
    const focused = element.contains(active) ? active : null
    const before = card?.id
    const pending = answering && answering.id === approval?.id ? answering.answer : null
    const spaces = snapshot?.spaces ?? []
    card = approvalCard(approval, { spaces, total, lost, pending, whole, locale: surface.locale })
    const computer = card && show && card.spaceId !== surface.space?.id ? card.computer : null
    const refused = refusal && refusal.id === card?.id ? refusal.text : null
    const ended = track.ended?.line ?? null
    element.inert = behind
    parts.write({ card, ended, refused, computer })
    // Never to a button: the card's own title, or where the page rests it.
    if (focused && (card?.id !== before || !onShow(focused))) {
      if (card) parts.title.focus()
      else rest()
    }
    announce()
    layout = JSON.stringify([card?.key, behind, ended, card?.count, card?.why, refused, computer, card?.buttons, card?.showAll])
    measure()
  }

  function update(): void {
    const { snapshot, lost } = surface.store
    track = look(track, { snapshot, now: now(), lost, answering: answering?.id ?? null })
    cancelEnded?.()
    cancelEnded = track.ended ? setTimer(update, Math.max(1, track.ended.until - now())) : undefined
    draw()
  }

  return {
    element,
    /** The page calls this as it draws. */
    update,
    /** While the page asks a question of its own over the card. */
    setBehind(on: boolean): void {
      if (on === behind) return
      behind = on
      draw()
    },
    dispose(): void {
      cancelEnded?.()
      observer.disconnect()
      view.removeEventListener('resize', measure)
      view.removeEventListener('scroll', measure, { capture: true })
      for (const press of PRESSES) view.removeEventListener(press, second, true)
    }
  }
}
