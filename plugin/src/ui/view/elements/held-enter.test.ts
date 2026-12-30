import { assert, test } from 'orca/testing'
import { stopHeldEnter } from './held-enter.ts'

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
  const remove = stopHeldEnter(document as unknown as Document)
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

test('the first Enter, Space, and keys outside a button are left alone', () => {
  const { stopped } = setUp()
  assert.equal(stopped('Enter', false, true), false)
  assert.equal(stopped(' ', true, true), false)
  assert.equal(stopped('Enter', true, false), false) // a text field, or the picture
})

test('removing it leaves the page as it was', () => {
  const { stopped, remove } = setUp()
  remove()
  assert.equal(stopped('Enter', true, true), false)
})
