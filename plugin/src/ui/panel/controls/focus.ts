// Keeps the keyboard's place while a part is redrawn.

/** True when neither this element nor anything around it is hidden. */
export function onShow(node: HTMLElement): boolean {
  for (let at: HTMLElement | null = node; at; at = at.parentElement) if (at.hidden) return false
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
  const next = had.isConnected && onShow(had) ? had : onShow(fallback) ? fallback : null
  if (next && document.activeElement !== next) next.focus({ preventScroll: true })
}
