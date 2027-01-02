// The one polite live region for the sidebar's parts. It is placed outside everything that gets
// hidden, or its first words go unheard.

import { el } from '../../view/elements/el.ts'

export function createAnnouncer() {
  const element = el('p', { class: 'pk-sr pk-news', 'aria-live': 'polite' })
  return {
    element,
    say(text: string): void {
      // A new text node each time, so the same words are heard again.
      element.textContent = text
    },
    /** Takes `text` back out. Words said since by another part stay. */
    unsay(text: string): void {
      if (element.textContent === text) element.textContent = ''
    }
  }
}
