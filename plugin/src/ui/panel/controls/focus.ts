// Keeps the keyboard's place while a part is redrawn, and says when it is not to be moved.

import { onShow } from '../../view/elements/on-show.ts'

/**
 * True while the person types: the focus is in the picture, a text box or a field. In `answering`,
 * the form that a refusal answers, they are waiting for that answer instead.
 */
export function typing(focused: Element | null, answering?: Element): boolean {
  const tag = focused?.tagName.toLowerCase()
  if (tag !== 'canvas' && tag !== 'textarea' && tag !== 'input') return false
  return !answering?.contains(focused)
}

/**
 * What a list or a view was opened from, and the computer on show as it opened. `ofNoComputer` when
 * the opener acts on none, so which one is on show by now does not matter.
 */
export type Opened = { opener: HTMLElement | null; shown: string | null; ofNoComputer?: boolean }

/**
 * Gives the focus back to what a list or a view was opened from, and says whether it could. Only as
 * the person closes it, on the computer it was opened on unless the opener belongs to none: a key
 * meant for one that closed by itself would press whatever got the focus, and for another computer
 * the same button acts on that one.
 * Never to the picture: what is typed next would go to the computer. A click on it gives it the keys.
 */
export function focusBack(
  { opener, shown: openedOn, ofNoComputer = false }: Opened,
  { pressed, shown, body }: { pressed: boolean; shown: string | null; body: Element }
): boolean {
  if (!pressed || (!ofNoComputer && shown !== openedOn)) return false
  if (!opener || opener === body || opener.tagName.toLowerCase() === 'canvas') return false
  if (!opener.isConnected || !onShow(opener)) return false
  opener.focus()
  return true
}

/**
 * Runs `change`. If the focus was inside `part`, it stays where it was, a row that moved included.
 * If what had it has gone, it goes to `fallback`, when that is still on show.
 */
export function keepingFocus(part: HTMLElement, fallback: HTMLElement, change: () => void): void {
  const document = part.ownerDocument
  const had = document.activeElement as HTMLElement | null
  const inside = part.contains(had)
  change()
  if (!inside || !had) return
  // The change itself may have moved it, as a question does that gives it back to its button.
  const now = document.activeElement as HTMLElement | null
  if (now !== had && part.contains(now) && onShow(now!)) return
  const next = had.isConnected && onShow(had) ? had : onShow(fallback) ? fallback : null
  if (next && document.activeElement !== next) next.focus({ preventScroll: true })
}
