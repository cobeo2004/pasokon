import { afterEach, assert, beforeEach, test } from 'orca/testing'
import { useFakeDocument, type FakeElement } from '../../testing/fake-dom.ts'
import { space } from '../../testing/snapshots.ts'
import type { Surface } from '../surface/surface.ts'
import { createSpaceMenu } from './space-menu.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

/** The menu on a page, over a surface that keeps what was asked of it and answers nothing. */
function setUp() {
  const calls: string[] = []
  const surface = {
    document: fake.document,
    ready: true,
    store: { lost: false },
    request: (name: string) => {
      calls.push(name)
      return new Promise(() => {})
    }
  }
  const made = createSpaceMenu(surface as unknown as Surface, { remove: true, rest: () => {} })
  const [button, list] = (made.menu as unknown as FakeElement).children as [FakeElement, FakeElement]
  const question = made.question as unknown as FakeElement
  fake.document.body.append(made.menu as unknown as FakeElement, question)
  made.update(space('app'))
  return {
    made,
    surface,
    calls,
    asked: () => !question.hidden,
    choose(label: string) {
      if (list.hidden) button.click()
      const found = list.children.find((item) => item.children[0]!.textContent === label)
      assert.ok(found, `there is no item ${label}`)
      found.click()
    },
    /** Each different "off, why" among the items. */
    states: () => [...new Set(list.children.map((item) => `${item.getAttribute('aria-disabled')} ${item.children[1]!.textContent}`))]
  }
}

for (const label of ['Stop…', 'Reset…', 'Delete…']) {
  test(`an open ${label} question is withdrawn when pasokon stops being ready, and every item is off`, () => {
    const menu = setUp()
    menu.choose(label)
    assert.equal(menu.asked(), true)
    menu.surface.ready = false
    menu.made.update(space('app'))
    assert.equal(menu.asked(), false)
    assert.deepEqual(menu.states(), ["true pasokon isn't ready"])
    menu.choose('Suspend')
    assert.equal(menu.calls.includes('space.run'), false)
  })
}
