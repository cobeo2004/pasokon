export type Child = Node | string | null | undefined | false

export function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  _props: Record<string, unknown> | null = null,
  ..._children: Child[]
): HTMLElementTagNameMap[K] {
  return document.createElement(tag)
}

export function setText(_node: { textContent: string | null }, _text: string): void {}
