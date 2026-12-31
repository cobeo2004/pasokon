// A confirmation asked in place (ui-plan section 8): focus starts on Cancel, and Escape cancels.
// The focus goes back to what asked only on the person's own answer. A question withdrawn by itself
// leaves it where the asker says: what asked may act on something else by now.

import { el } from './el.ts'
import { CANCEL } from '../words.ts'

let made = 0

export function createConfirm() {
  const id = `pk-confirm-${++made}`
  const question = el('p', { id })
  const no = el('button', { type: 'button', class: 'pk-button' }, CANCEL)
  const yes = el('button', { type: 'button', class: 'pk-button pk-button--danger' })
  const element = el(
    'div',
    { class: 'pk-confirm', role: 'alertdialog', 'aria-labelledby': id, hidden: true },
    question,
    el('div', { class: 'pk-actions' }, no, yes)
  )
  type Ask = { question: string; yes: string; opener: HTMLElement; onAnswer: (yes: boolean) => void }
  let waiting: { ask: Ask; rest: () => void } | null = null

  /** Takes the question down, unanswered so far, and says whether it had the focus. */
  function take() {
    if (!waiting) return null
    const was = { ...waiting, hadFocus: element.contains(element.ownerDocument.activeElement) }
    waiting = null
    element.hidden = true
    return was
  }

  function finish(answer: boolean): void {
    const was = take()
    if (!was) return
    const { opener, onAnswer } = was.ask
    onAnswer(answer) // may put the opener back on show
    if (was.hadFocus && opener.isConnected) opener.focus()
  }

  no.addEventListener('click', () => finish(false))
  yes.addEventListener('click', () => finish(true))
  element.addEventListener('keydown', (event) => {
    if (event.key !== 'Escape') return
    event.preventDefault()
    event.stopPropagation()
    finish(false)
  })

  return {
    element,
    get open() {
      return waiting !== null
    },
    /**
     * Shows the question where the element sits. The person's answer returns the focus to `opener`;
     * `rest` places it if the question is withdrawn while it holds it.
     */
    ask(ask: Ask, rest: () => void): void {
      // One already asked is answered no, and moves nothing: the new one takes the focus.
      take()?.ask.onAnswer(false)
      waiting = { ask, rest }
      question.textContent = ask.question
      yes.textContent = ask.yes
      element.hidden = false
      no.focus()
    },
    /** What was asked about is gone. */
    cancel(): void {
      const was = take()
      if (!was) return
      was.ask.onAnswer(false)
      if (was.hadFocus) was.rest()
    }
  }
}
