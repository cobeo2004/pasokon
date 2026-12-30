import { assert, test } from 'orca/testing'
import { stopHeldKeys } from './held-keys.ts'

/** A document that keeps its capture listeners, and what a key on each kind of target comes to. */
function setUp() {
  const listeners = new Set<(event: unknown) => void>()
  const document = {
    addEventListener: (type: string, run: (event: unknown) => void, capture?: boolean) => {
      if (type === 'keydown' && capture === true) listeners.add(run)
    },
    removeEventListener: (type: string, run: (event: unknown) => void, capture?: boolean) => {
      if (type === 'keydown' && capture === true) listeners.delete(run)
    }
  }
  const remove = stopHeldKeys(document as unknown as Document)
  const stopped = (key: string, repeat: boolean, inButton: boolean) => {
    let prevented = false
    const target = { closest: (selector: string) => (inButton && selector === 'button' ? {} : null) }
    for (const run of listeners) run({ key, repeat, target, preventDefault: () => (prevented = true) })
    return prevented
  }
  return { stopped, remove }
}

test('a repeated Enter on a button clicks nothing', () => {
  assert.equal(setUp().stopped('Enter', true, true), true)
})

// A Space clicks as it is let go, on the button that has the focus by then: one that moved there while
// the Space was held would be pressed, though the Space began on another.
test('a repeated Space on a button clicks nothing either', () => {
  assert.equal(setUp().stopped(' ', true, true), true)
})

test('a fresh Enter or Space, and keys outside a button, are left alone', () => {
  const { stopped } = setUp()
  assert.equal(stopped('Enter', false, true), false)
  assert.equal(stopped(' ', false, true), false)
  assert.equal(stopped('Enter', true, false), false) // a text field, or the picture
  assert.equal(stopped(' ', true, false), false)
  assert.equal(stopped('a', true, true), false)
})

test('removing it leaves the page as it was', () => {
  const { stopped, remove } = setUp()
  remove()
  assert.equal(stopped('Enter', true, true), false)
})
