// The elements of the approval card and what is written into them. Text goes in as text only, and
// the agent's words stand in a box apart from ours.

import { el, setText } from '../elements/el.ts'
import type { Answer, ApprovalCard } from './approval-model.ts'
import * as words from './approval-words.ts'

export type Drawn = {
  /** Null when there is nothing to answer. */
  card: ApprovalCard | null
  /** Why the last one ended by itself. */
  ended: string | null
  /** Why the last answer to this one failed. */
  refused: string | null
  /** The computer the card has a button to show, or null. */
  computer: string | null
}

let made = 0

const button = (name = 'pk-button') => el('button', { type: 'button', class: name })
const muted = () => el('p', { class: 'pk-approval-muted' })
/** Writes the text and hides what has none. */
function line(node: HTMLElement, text: string | null): void {
  setText(node, text ?? '')
  node.hidden = !text
}

export function createApprovalParts() {
  const id = `pk-approval-${++made}`
  const ended = el('p', { class: 'pk-approval-ended' })
  const [before, computer, after] = [el('span'), el('bdi'), el('span')]
  const title = el('h2', { id: `${id}-title`, class: 'pk-approval-title', tabIndex: -1 }, before, computer, after)
  const count = el('span', { class: 'pk-approval-muted pk-approval-count' })

  const word = el('dt', { id: `${id}-target` })
  const credential = el('bdi')
  const calls = el('bdi')
  const head = el('span', { class: 'pk-approval-raw' })
  const gap = el('span', { class: 'pk-approval-left' })
  const tail = el('span', { class: 'pk-approval-raw' })
  const target = el('div', { class: 'pk-approval-target', tabIndex: 0, role: 'group', 'aria-labelledby': word.id }, head, gap, tail)
  const values = el(
    'dl',
    { class: 'pk-approval-values' },
    el('dt', null, words.CREDENTIAL),
    el('dd', null, credential),
    word,
    el('dd', null, target),
    el('dt', null, words.CALLS_ITSELF),
    el('dd', null, calls)
  )

  const showAll = button()
  showAll.textContent = words.SHOW_ALL
  const waits = muted()
  waits.className += ' pk-approval-waits'
  const shownName = el('bdi')
  const showComputer = button('pk-button pk-approval-show')
  showComputer.append(words.SHOW, shownName)
  const answers: Record<Answer, HTMLButtonElement> = { deny: button(), once: button(), session: button() }
  const session = muted()
  session.className += ' pk-approval-session'
  const why = el('p', { class: 'pk-approval-why' })
  const refused = el('p', { class: 'pk-error pk-approval-refused' })

  const ask = el(
    'div',
    { class: 'pk-approval-ask' },
    el('div', { class: 'pk-approval-head' }, title, count),
    values,
    showAll,
    waits,
    showComputer,
    el('div', { class: 'pk-actions' }, answers.deny, answers.once, answers.session),
    session,
    why,
    refused
  )
  const element = el('section', { class: 'pk-approval', hidden: true }, ended, ask)

  return {
    element,
    title,
    answers,
    showAll,
    showComputer,
    write(drawn: Drawn): void {
      const { card } = drawn
      element.hidden = !card && !drawn.ended
      line(ended, drawn.ended)
      ask.hidden = !card
      // Named by its title only while there is one to read.
      if (card) element.setAttribute('aria-labelledby', title.id)
      else element.removeAttribute('aria-labelledby')
      if (!card) return
      const [ours, name, rest] = words.titleParts(card.computer)
      setText(before, ours)
      setText(computer, name)
      setText(after, rest)
      line(count, card.count)
      setText(credential, card.credential)
      setText(word, card.target.label)
      const { cut } = card.target
      setText(head, cut ? cut.head : card.target.text)
      line(gap, cut?.left ?? null)
      line(tail, cut?.tail ?? null)
      setText(calls, card.calls)
      showAll.hidden = !card.showAll
      setText(waits, card.waits)
      showComputer.hidden = drawn.computer === null
      setText(shownName, drawn.computer ?? '')
      for (const { answer, text, off } of card.buttons) {
        setText(answers[answer], text)
        // Not `disabled`, which would take the focus off the button that was pressed.
        answers[answer].setAttribute('aria-disabled', String(off))
      }
      setText(session, card.session)
      line(why, card.why)
      line(refused, drawn.refused)
    }
  }
}
