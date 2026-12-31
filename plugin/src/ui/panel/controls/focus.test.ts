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

/** Closes what `opener` opened while `app` was on show: by the person, and still on `app`, unless said. */
const back = (opener: FakeElement | null, { pressed = true, shown = 'app' as string | null } = {}) =>
  focusBack(
    { opener: opener as unknown as HTMLElement | null, shown: 'app' },
    { pressed, shown, body: fake.document.body as unknown as Element }
  )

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

test('only when the person closed it, and on the computer it was opened on', () => {
  for (const how of [{ pressed: false }, { shown: 'docs' }, { shown: null }, { pressed: false, shown: 'docs' }]) {
    assert.equal(back(added('button'), how), false, JSON.stringify(how))
    assert.ok(fake.document.activeElement === null)
  }
})

test('an opener that belongs to no computer gets the focus back whichever is on show, on Close only', () => {
  const opener = added('button')
  const from = { opener: opener as unknown as HTMLElement, shown: 'app', ofNoComputer: true }
  const body = fake.document.body as unknown as Element
  assert.equal(focusBack(from, { pressed: false, shown: 'web', body }), false)
  assert.equal(focusBack(from, { pressed: true, shown: 'web', body }), true)
  assert.ok(fake.document.activeElement === opener)
})
