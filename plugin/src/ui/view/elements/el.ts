// Makes elements. Text only ever goes in as text, so nothing an agent or a computer says can be markup.

export type Child = Node | string | null | undefined | false

const PARSED = new Set(['innerHTML', 'outerHTML'])

/**
 * `class` sets the class; an `on…` function listens; a name with a dash, and `role`, become
 * attributes; anything else sets the property. A prop that is false, null or undefined is left alone.
 */
export function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  props: Record<string, unknown> | null = null,
  ...children: Child[]
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag)
  for (const [name, value] of Object.entries(props ?? {})) {
    if (PARSED.has(name)) throw new Error(`el does not set ${name}`)
    if (value === false || value === null || value === undefined) continue
    if (name === 'class') node.className = String(value)
    else if (name.startsWith('on') && typeof value === 'function') node.addEventListener(name.slice(2), value as EventListener)
    else if (name === 'role' || name.includes('-')) node.setAttribute(name, String(value))
    else (node as unknown as Record<string, unknown>)[name] = value
  }
  // `append` makes a text node of a string.
  for (const child of children) if (child !== null && child !== undefined && child !== false) node.append(child)
  return node
}

/** Writes only a change, so a repeated render does not disturb a selection or a screen reader. */
export function setText(node: { textContent: string | null }, text: string): void {
  if (node.textContent !== text) node.textContent = text
}

/** Makes these the children, moving only what is out of place: a node that moves loses its focus. */
export function setChildren(host: Element, nodes: readonly Element[]): void {
  nodes.forEach((node, i) => {
    if (host.children[i] !== node) host.insertBefore(node, host.children[i] ?? null)
  })
  while (host.children.length > nodes.length) host.lastElementChild!.remove()
}
