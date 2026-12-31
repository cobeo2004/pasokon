// Whether something is hidden, by the attribute alone: the styles are not asked.

/** True when neither this element nor anything around it is hidden. */
export function onShow(node: HTMLElement): boolean {
  for (let at: HTMLElement | null = node; at; at = at.parentElement) if (at.hidden) return false
  return true
}
