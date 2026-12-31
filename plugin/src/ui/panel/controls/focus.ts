// Keeps the keyboard's place while a part is redrawn, and says when it is not to be moved.

/**
 * True while the person types: the focus is in the picture, a text box or a field. In `answering`,
 * the form that a refusal answers, they are waiting for that answer instead.
 */
export function typing(focused: Element | null, answering?: Element): boolean {
  const tag = focused?.tagName.toLowerCase()
  if (tag !== 'canvas' && tag !== 'textarea' && tag !== 'input') return false
  return !answering?.contains(focused)
}

/** True when neither this element nor anything around it is hidden. */
export function onShow(node: HTMLElement): boolean {
  for (let at: HTMLElement | null = node; at; at = at.parentElement) if (at.hidden) return false
  return true
}

/**
 * Gives the focus back to what a list or a view was opened from, and says whether it could. Never to
 * the picture: what is typed next would go to the computer, and whoever was in the list or the view
 * did not mean that. A click on the picture gives it the keys again.
 */
export function focusBack(opener: HTMLElement | null, body: Element): boolean {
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
