// A press that begins on one Space must never act on another. A Snapshot can arrive while a button is
// held down, and change what the button stands for before it is let go.

/**
 * Runs `run` on a click only if the button stands for what it did when it was pressed. `target`
 * names that, or is null while there is nothing to act on.
 */
export function onPress(button: HTMLElement, target: () => string | null, run: (target: string) => void): void {
  let pressed: string | null = null
  button.addEventListener('pointerdown', () => (pressed = target()))
  button.addEventListener('click', (event) => {
    const now = target()
    // A click with no press, from a keyboard or a screen reader, goes by what is there now.
    if (now !== null && (event.detail === 0 || now === pressed)) run(now)
  })
}
