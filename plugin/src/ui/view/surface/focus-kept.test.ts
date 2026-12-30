// When the answer to Take Control may give the picture the focus.

import { assert, test } from 'orca/testing'
import { focusKept } from './focus-kept.ts'

const element = () => ({}) as HTMLElement

/** A document with the focus on `at` as Take Control is asked for. */
function asked(at: 'button' | 'canvas' | 'body') {
  const parts = { body: element(), canvas: element(), button: element() }
  let focus = true
  const document = { body: parts.body, activeElement: parts[at] as Element, hasFocus: () => focus }
  const may = focusKept(document as unknown as Document, parts.canvas)
  return {
    ...parts,
    may,
    moveTo: (next: HTMLElement) => void (document.activeElement = next),
    leaveDocument: () => void (focus = false)
  }
}

test('the picture may take the focus while it is where it was at the press', () => {
  assert.equal(asked('button').may(), true)
})

test('or on the body, as what had it was hidden or removed', () => {
  const r = asked('button')
  r.moveTo(r.body)
  assert.equal(r.may(), true)
})

test('or on the picture already', () => {
  const r = asked('button')
  r.moveTo(r.canvas)
  assert.equal(r.may(), true)
})

test('not once the person has moved it to a field', () => {
  for (const at of ['button', 'canvas', 'body'] as const) {
    const r = asked(at)
    r.moveTo(element())
    assert.equal(r.may(), false, at)
  }
})

test('nor to another button', () => {
  const r = asked('canvas')
  r.moveTo(r.button)
  assert.equal(r.may(), false)
})

test('nor while the document is without the focus, wherever it is within it', () => {
  for (const at of ['button', 'canvas', 'body'] as const) {
    const r = asked(at)
    r.leaveDocument()
    assert.equal(r.may(), false, at)
  }
})
