// Giving the focus back to what a list or a view was opened from.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import { useFakeDocument, type FakeElement } from '../../testing/fake-dom.ts'
import { focusBack } from './focus.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

function added(tag: string): FakeElement {
  const node = fake.document.createElement(tag)
  fake.document.body.append(node)
  return node
}

const back = (opener: FakeElement | null) =>
  focusBack(opener as unknown as HTMLElement | null, fake.document.body as unknown as Element)

test('the focus goes back to a button or a field that is still on show', () => {
  for (const tag of ['button', 'input']) {
    const opener = added(tag)
    assert.equal(back(opener), true)
    assert.ok(fake.document.activeElement === opener)
  }
})

test('never to the picture, however it is written, nor to the body, to what is hidden or gone, or to nothing', () => {
  const hidden = added('button')
  hidden.hidden = true
  const gone = fake.document.createElement('button')
  for (const opener of [added('canvas'), added('CANVAS'), fake.document.body, hidden, gone, null]) {
    assert.equal(back(opener), false)
    assert.ok(fake.document.activeElement === null)
  }
})
