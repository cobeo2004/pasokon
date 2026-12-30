// Whether the answer to Take Control may give the picture the focus. It must not take the keyboard
// from someone typing: what they type next would go to the computer.

/**
 * Call as the request goes out. The answer says whether the focus may move to `canvas` now: the
 * document has the focus, and the person has not taken it elsewhere since.
 */
export function focusKept(document: Document, canvas: HTMLElement): () => boolean {
  const before = document.activeElement
  return () => {
    // Without the document's focus they are typing elsewhere in Orca, and `focus()` would take that.
    if (!document.hasFocus()) return false
    const now = document.activeElement
    // The body: what had the focus was hidden or removed.
    return now === before || now === document.body || now === canvas
  }
}
