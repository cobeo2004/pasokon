// When the answer to Take Control may give the picture the focus.

import { assert, test } from 'orca/testing'
import { focusKept } from './focus-kept.ts'

const element = (tagName = 'BUTTON') => ({ tagName }) as HTMLElement

/** A document with the focus on `at` as Take Control is asked for. */
function asked(at: 'button' | 'canvas' | 'body' | 'input' | 'textarea') {
  const parts = { body: element(), canvas: element(), button: element(), input: element('INPUT'), textarea: element('TEXTAREA') }
  let focus = true
  const listeners = new Set<(event: unknown) => void>()
  const document = {
    body: parts.body,
    activeElement: parts[at] as Element,
    hasFocus: () => focus,
    addEventListener: (type: string, run: (event: unknown) => void) => void (type === 'focusin' && listeners.add(run)),
    removeEventListener: (type: string, run: (event: unknown) => void) => void (type === 'focusin' && listeners.delete(run))
  }
  const may = focusKept(document as unknown as Document, parts.canvas)
  return {
    ...parts,
    may,
    listening: () => listeners.size,
    /** The focus goes to `next`. As in a browser, going to the body is not a `focusin`. */
    moveTo(next: HTMLElement) {
      document.activeElement = next
      if (next !== parts.body) for (const run of listeners) run({ target: next })
    },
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

test('nor while it is in a field, though the press came with it there, as a screen reader’s does', () => {
  for (const at of ['input', 'textarea'] as const) assert.equal(asked(at).may(), false, at)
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

test('or on the body from the start, as after a screen reader’s click', () => {
  assert.equal(asked('body').may(), true)
})

test('not on the body where the press came from the picture: the person left it', () => {
  const r = asked('canvas')
  r.moveTo(r.body)
  assert.equal(r.may(), false)
})

test('nor on the body once a field has had it, from wherever the press came', () => {
  for (const at of ['button', 'canvas', 'body'] as const) {
    const r = asked(at)
    r.moveTo(element())
    r.moveTo(r.body)
    assert.equal(r.may(), false, at)
  }
})

test('the button getting it again before it is hidden does not count as a visit elsewhere', () => {
  const r = asked('button')
  r.moveTo(r.button)
  r.moveTo(r.body)
  assert.equal(r.may(), true)
})

test('nothing listens once the answer is in, whichever it is', () => {
  for (const [at, may] of [['button', true], ['canvas', false]] as const) {
    const r = asked(at)
    r.moveTo(r.body)
    assert.equal(r.listening(), 1)
    assert.equal(r.may(), may)
    assert.equal(r.listening(), 0)
  }
})
