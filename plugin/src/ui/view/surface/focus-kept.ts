// Whether the answer to Take Control may give the picture the focus. It must not take the keyboard
// from someone typing: what they type next would go to the computer.

/**
 * Call as the request goes out, and call the answer once, as soon as the request is answered
 * whatever the answer is: it also stops listening. It says whether the focus may move to `canvas`
 * now: the document has the focus, and the person has not taken it elsewhere since.
 */
export function focusKept(document: Document, canvas: HTMLElement): () => boolean {
  const before = document.activeElement
  let visited = false
  const seen = (event: Event) => void (visited ||= event.target !== before)
  document.addEventListener('focusin', seen)
  return () => {
    document.removeEventListener('focusin', seen)
    // Without the document's focus they are typing elsewhere in Orca, and `focus()` would take that.
    if (!document.hasFocus()) return false
    const now = document.activeElement
    if (now === canvas) return true
    // A field keeps it even where the press came with it there: a screen reader presses a button
    // without the focus leaving what is being typed in.
    if (now !== document.body) return now === before && !/^(input|textarea)$/i.test(now?.tagName ?? '')
    // On the body, what had it may only have been hidden, as the button is by a Snapshot that comes
    // first. Not where another element has had it since, or where the person left the picture.
    return !visited && before !== canvas
  }
}
