// A press that begins on one Space must never act on another. A Snapshot can arrive while a button is
// held down, by a pointer or a key, and change what the button stands for before the click.

/**
 * Runs `run` on a click only if the button stands for what it did when it was pressed. `target`
 * names that, or is null while there is nothing to act on.
 */
export function onPress(button: HTMLElement, target: () => string | null, run: (target: string) => void): void {
  /** What it stood for as the pointer went down. */
  let pointed: string | null = null
  /**
   * What it stood for as a key went down, until that key's click. A key's click has `detail` 0, as
   * a screen reader's has, so the key has to be noted apart from the pointer, which can be down too.
   */
  let keyed: { on: string | null } | null = null
  button.addEventListener('pointerdown', () => (pointed = target()))
  button.addEventListener('keydown', (event) => {
    if ((event.key === 'Enter' || event.key === ' ') && !event.repeat) keyed = { on: target() }
  })
  // Space clicks as it is let go; one let go elsewhere never does.
  button.addEventListener('blur', () => (keyed = null))
  button.addEventListener('click', (event) => {
    const now = target()
    let began = pointed
    if (event.detail === 0) {
      // A click with no press at all, from a screen reader, goes by what is there now.
      began = keyed ? keyed.on : now
      keyed = null
    }
    if (now !== null && now === began) run(now)
  })
}
