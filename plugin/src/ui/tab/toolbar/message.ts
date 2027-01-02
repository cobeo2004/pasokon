// The line that says how a Clipboard or Project press went, and what became of a project's job, for a
// few seconds.

import { el } from '../../view/elements/el.ts'

export const SHOWN_MS = 4000
const CLASS = 'pk-tab-message'

export function createMessage(setTimer: (run: () => void, ms: number) => () => void) {
  // Always in the page: a live region that appears with its text is not announced.
  const element = el('p', { class: CLASS, 'aria-live': 'polite' })
  let cancel: (() => void) | null = null
  /** The Space the text is about, while there is one. */
  let spaceId: string | null = null

  function clear(): void {
    cancel?.()
    cancel = null
    spaceId = null
    element.textContent = ''
  }

  return {
    element,
    clear,
    say(about: string, { text, failed }: { text: string; failed: boolean }): void {
      clear()
      spaceId = about
      element.className = failed ? `${CLASS} pk-error` : CLASS
      // A new text node each time, or the same words are not spoken again.
      element.textContent = text
      cancel = setTimer(clear, SHOWN_MS)
    },
    /** The Space now on show, or null. */
    about(shown: string | null): void {
      if (spaceId !== null && spaceId !== shown) clear()
    }
  }
}
