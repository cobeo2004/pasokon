// What failed, or what is wrong with `.pasokon.json`: a sentence, its details, Show output and
// Dismiss. All of it comes from the project, so it goes in as text.

import { el, setText } from '../../view/elements/el.ts'
import type { Listed, ProjectFailure } from '../../view/project/project-model.ts'
import { DISMISS, MISTAKE, SHOW_OUTPUT } from '../../view/project/project-words.ts'
import { pressButton, turnOff } from '../controls/press-button.ts'

export function createFailure({
  target,
  onOutput,
  onDismiss
}: {
  /** What a press of one of the two stands for now. */
  target: (what: 'output' | 'dismiss') => string
  onOutput: () => void
  onDismiss: () => void
}) {
  const message = el('p', { class: 'pk-error' })
  const list = el('ul', { class: 'pk-project-details' })
  const more = el('p', { class: 'pk-muted' })
  const output = pressButton(SHOW_OUTPUT, { target: () => target('output'), run: onOutput })
  const dismiss = pressButton(DISMISS, { target: () => target('dismiss'), run: onDismiss })
  const actions = el('div', { class: 'pk-actions' }, output, dismiss)
  const element = el('div', { class: 'pk-project-failure', hidden: true }, message, list, more, actions)
  /** The details drawn, so that an unchanged list is not made again. */
  let drawn = ''

  function show({ details, more: left }: Listed): void {
    const next = JSON.stringify(details)
    if (next !== drawn) list.replaceChildren(...details.map((line) => el('li', null, line)))
    drawn = next
    list.hidden = details.length === 0
    more.hidden = left === null
    setText(more, left ?? '')
  }

  return {
    element,
    update(failure: ProjectFailure | null, mistake: Listed | null): void {
      const found = failure ?? mistake
      element.hidden = !found
      setText(message, failure?.message ?? (mistake ? MISTAKE : ''))
      show(found ?? { details: [], more: null })
      actions.hidden = !failure
      if (!failure) return
      output.hidden = !failure.output
      turnOff(output, failure.outputOff)
      turnOff(dismiss, failure.dismiss.off)
    }
  }
}
