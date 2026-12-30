// A button of the sidebar's own parts. It acts only on what it was pressed on (view/elements/press.ts),
// and can be off without losing the focus.

import { el } from '../../view/elements/el.ts'
import { onPress } from '../../view/elements/press.ts'

export function pressButton(
  label: string,
  {
    class: name = 'pk-button',
    target,
    run
  }: {
    class?: string
    /** Names what the button stands for now. */
    target: () => string
    run: () => void
  }
): HTMLButtonElement {
  const button = el('button', { type: 'button', class: name }, label)
  onPress(button, () => (button.getAttribute('aria-disabled') === 'true' ? null : target()), run)
  return button
}

/** Not `disabled`, which would take the focus off a button that is busy. */
export function turnOff(button: HTMLElement, off: boolean): void {
  button.setAttribute('aria-disabled', String(off))
}
