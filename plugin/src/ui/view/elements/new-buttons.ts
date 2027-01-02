// A button that has just appeared takes no press that begins soon after: the second click of a
// double-click was meant for what stood there before. It looks no different.

/** The buttons on show under this one. */
function buttonsIn(node: Element): Element[] {
  if ((node as HTMLElement).hidden) return []
  if (node.tagName.toLowerCase() === 'button') return [node]
  return Array.from(node.children).flatMap(buttonsIn)
}

/** The points of a button that are looked at, as parts of its width and height. Not its corners, which are round. */
const POINTS = [[0.5, 0.5], [0.2, 0.5], [0.8, 0.5], [0.5, 0.2], [0.5, 0.8]] as const

/**
 * Where a button is in the window and whether something lies over it, as one text. As a `stamp`, a
 * button that moved, or was uncovered, is then new: a pointer may be resting where it came to.
 */
export function whereIs(button: Element): string {
  const { left, top, width, height } = button.getBoundingClientRect()
  const document = button.ownerDocument
  const covered = POINTS.some(([x, y]) => {
    const hit = document.elementFromPoint?.(left + width * x, top + height * y)
    return hit !== undefined && !(hit && button.contains(hit))
  })
  return `${[left, top, width, height].map(Math.round).join(' ')} ${covered}`
}

/**
 * Guards every button under `part`, and answers the look to take after each draw. `of` names what
 * makes the same button another one: the computer on show, or what is being asked. For `ms` after it
 * appeared, after `of` changed or after its `stamp` did, a button takes no press.
 */
export function guardNewButtons(
  part: HTMLElement,
  setTimer: (run: () => void, ms: number) => () => void,
  ms: number,
  stamp: (button: Element) => string = () => ''
) {
  /** The buttons on show at the last look with their stamps, and what ends the wait of those still new. */
  let shown = new Map<Element, string>()
  const waiting = new Map<Element, () => void>()
  let last: string | null = null
  /** The button a press began on too soon, until its click. */
  let early: Element | null = null

  /** The guarded button an event came to, which may be on something the button holds. */
  function buttonOf(event: Event): Element | null {
    for (let at = event.target as Element | null; at && at !== part; at = at.parentElement) {
      if (at.tagName.toLowerCase() === 'button') return at
    }
    return null
  }

  function begins(event: Event): void {
    const button = buttonOf(event)
    early = button && waiting.has(button) ? button : null
  }

  // Listening as the event comes down, before the button's own listeners.
  part.addEventListener('pointerdown', begins, true)
  part.addEventListener('keydown', (event) => (event.key === 'Enter' || event.key === ' ') && !event.repeat && begins(event), true)
  part.addEventListener(
    'click',
    (event) => {
      const button = buttonOf(event)
      const soon = button !== null && (button === early || waiting.has(button))
      early = null
      if (!soon) return
      event.preventDefault()
      event.stopPropagation()
    },
    true
  )

  return (of: string | null): void => {
    if (of !== last) shown = new Map()
    last = of
    const now = new Map(buttonsIn(part).map((button) => [button, stamp(button)]))
    for (const [button, mark] of now) {
      if (shown.get(button) === mark) continue
      waiting.get(button)?.()
      waiting.set(button, setTimer(() => void waiting.delete(button), ms))
    }
    shown = now
  }
}
