// Where the focus goes as a question is answered, withdrawn or replaced.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import { useFakeDocument, type FakeElement } from '../../testing/fake-dom.ts'
import { press } from '../../testing/fake-surface.ts'
import { createConfirm } from './confirm.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

/** A question asked from `opener`, and what was answered and how often `rest` placed the focus. */
function asked() {
  const confirm = createConfirm()
  const element = confirm.element as unknown as FakeElement
  const opener = fake.document.createElement('button')
  const quiet = fake.document.createElement('h2')
  fake.document.body.append(opener, quiet, element)
  const answers: boolean[] = []
  let rested = 0
  const ask = () =>
    confirm.ask(
      { question: 'Stop?', yes: 'Stop', opener: opener as unknown as HTMLElement, onAnswer: (yes) => void answers.push(yes) },
      () => (rested++, quiet.focus())
    )
  ask()
  const [no, yes] = element.children[1]!.children as [FakeElement, FakeElement]
  return { confirm, element, opener, quiet, no, yes, ask, answers, rested: () => rested }
}

const focus = () => fake.document.activeElement

test('Cancel, Escape and yes are the person’s, so the focus goes back to what asked', () => {
  for (const answer of [
    (it: ReturnType<typeof asked>) => press(it.no),
    (it: ReturnType<typeof asked>) => press(it.yes),
    (it: ReturnType<typeof asked>) => void it.no.dispatch('keydown', { key: 'Escape' })
  ]) {
    const it = asked()
    answer(it)
    assert.ok(focus() === it.opener)
    assert.equal(it.rested(), 0)
  }
})

test('withdrawn while it holds the focus, it goes where the asker rests it, not to what asked', () => {
  const it = asked()
  it.confirm.cancel()
  assert.ok(focus() === it.quiet)
  assert.deepEqual([it.rested(), it.answers, it.element.hidden], [1, [false], true])
})

test('withdrawn while the focus is elsewhere, it moves nothing', () => {
  const it = asked()
  it.opener.focus()
  it.confirm.cancel()
  assert.ok(focus() === it.opener)
  assert.equal(it.rested(), 0)
  it.confirm.cancel()
  assert.equal(it.answers.length, 1, 'there is nothing left to withdraw')
})

test('replaced by another question, it moves nothing: the new one takes the focus', () => {
  const it = asked()
  let opened = 0
  it.opener.focus = () => void opened++
  assert.ok(focus() === it.no, 'the one replaced holds the focus')
  it.ask()
  assert.ok(focus() === it.no)
  assert.deepEqual([it.rested(), opened, it.answers], [0, 0, [false]])
})
