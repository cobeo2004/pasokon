// A press that begins on one Space must never act on another. A Snapshot can arrive while a button is
// held down, by a pointer or a key, and change what the button stands for before the click.

/**
 * Runs `run` on a click only if the button stands for what it did when it was pressed. `target`
 * names that, or is null while there is nothing to act on.
 */
export function onPress(button: HTMLElement, target: () => string | null, run: (target: string) => void): void {
  let pressed: string | null = null
  /** A key's click has `detail` 0, as a screen reader's has, so the key has to be noted. */
  let keyed = false
  button.addEventListener('pointerdown', () => (pressed = target()))
  button.addEventListener('keydown', (event) => {
    if ((event.key !== 'Enter' && event.key !== ' ') || event.repeat) return
    pressed = target()
    keyed = true
  })
  // Space clicks as it is let go; one let go elsewhere never does.
  button.addEventListener('blur', () => (keyed = false))
  button.addEventListener('click', (event) => {
    const now = target()
    // A click with no press at all, from a screen reader, goes by what is there now.
    const pressless = event.detail === 0 && !keyed
    keyed = false
    if (now !== null && (pressless || now === pressed)) run(now)
  })
}
