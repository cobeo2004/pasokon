// A held Enter clicks again and again, on whatever has the focus by then: a menu's first item, the
// neighbour of a removed one, the button a question came from. So a repeated Enter clicks no button
// anywhere on the page. Text fields and the picture keep theirs, and Space clicks only once.

/** Installs that for the whole page, and answers how to take it away. */
export function stopHeldEnter(document: Document): () => void {
  const stop = (event: KeyboardEvent) => {
    if (event.key === 'Enter' && event.repeat && (event.target as Element).closest?.('button')) event.preventDefault()
  }
  // Capture, so that nothing under it can keep the key from getting here.
  document.addEventListener('keydown', stop, true)
  return () => document.removeEventListener('keydown', stop, true)
}
