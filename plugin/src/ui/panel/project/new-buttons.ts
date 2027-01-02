// A button that has just appeared in the section takes no press that begins in its first 500 ms: the
// second click of a double-click was meant for what stood there before. It looks no different.

export const SETTLE_MS = 500

/** The buttons on show under this one. */
function buttonsIn(node: Element): Element[] {
  if ((node as HTMLElement).hidden) return []
  if (node.tagName.toLowerCase() === 'button') return [node]
  return Array.from(node.children).flatMap(buttonsIn)
}

/**
 * Guards every button under `part`, the question's and the port's too, and answers the look to take
 * after each draw: the computer on show, or null.
 */
export function guardNewButtons(part: HTMLElement, setTimer: (run: () => void, ms: number) => () => void) {
  /** The buttons on show at the last look, and what ends the wait of those still new. */
  let shown: Element[] = []
  const waiting = new Map<EventTarget, () => void>()
  let computer: string | null = null
  /** The button a press began on too soon, until its click. */
  let early: EventTarget | null = null

  const begins = (event: Event) => (early = event.target && waiting.has(event.target) ? event.target : null)
  // Listening as the event comes down, before the button's own listeners.
  part.addEventListener('pointerdown', begins, true)
  part.addEventListener('keydown', (event) => (event.key === 'Enter' || event.key === ' ') && !event.repeat && begins(event), true)
  part.addEventListener(
    'click',
    (event) => {
      const soon = event.target === early || waiting.has(event.target!)
      early = null
      if (!soon) return
      event.preventDefault()
      event.stopPropagation()
    },
    true
  )

  return (of: string | null): void => {
    // On another computer the same button is another one.
    if (of !== computer) shown = []
    computer = of
    const now = buttonsIn(part)
    for (const button of now) {
      if (shown.includes(button)) continue
      waiting.get(button)?.()
      waiting.set(button, setTimer(() => void waiting.delete(button), SETTLE_MS))
    }
    shown = now
  }
}
