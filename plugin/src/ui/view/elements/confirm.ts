// A confirmation asked in place (ui-plan section 8): focus starts on Cancel, and Escape cancels.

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
  let waiting: { opener: HTMLElement; onAnswer: (yes: boolean) => void } | null = null

  function finish(answer: boolean): void {
    if (!waiting) return
    const { opener, onAnswer } = waiting
    waiting = null
    const hadFocus = element.contains(element.ownerDocument.activeElement)
    element.hidden = true
    onAnswer(answer) // may put the opener back on show
    if (hadFocus && opener.isConnected) opener.focus()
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
    /** Shows the question where the element sits. Focus returns to `opener` afterwards. */
    ask(ask: { question: string; yes: string; opener: HTMLElement; onAnswer: (yes: boolean) => void }): void {
      finish(false)
      waiting = ask
      question.textContent = ask.question
      yes.textContent = ask.yes
      element.hidden = false
      no.focus()
    },
    /** What was asked about is gone. */
    cancel(): void {
      finish(false)
    }
  }
}
