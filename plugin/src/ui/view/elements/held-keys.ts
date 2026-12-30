// A key held down acts again and again, or somewhere other than where it began. A held Enter clicks on
// whatever has the focus by then: a menu's first item, the neighbour of a removed one, the button a
// question came from. A Space clicks as it is let go, on the button that has the focus then. So a
// repeated Enter or Space on a button does nothing, anywhere on the page. Text fields and the picture
// keep theirs.

/** Installs that for the whole page, and answers how to take it away. */
export function stopHeldKeys(document: Document): () => void {
  const stop = (event: KeyboardEvent) => {
    if ((event.key === 'Enter' || event.key === ' ') && event.repeat && (event.target as Element).closest?.('button')) {
      event.preventDefault()
    }
  }
  // Capture, so that nothing under it can keep the key from getting here.
  document.addEventListener('keydown', stop, true)
  return () => document.removeEventListener('keydown', stop, true)
}
