import { afterEach, assert, beforeEach, test } from 'orca/testing'
import { useFakeDocument, type FakeElement } from '../../testing/fake-dom.ts'
import { createMenu, menuMove, type MenuItem } from './menu.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

test('arrow keys go round the menu, Home and End to its ends', () => {
  assert.equal(menuMove('ArrowDown', 0, 3), 1)
  assert.equal(menuMove('ArrowDown', 2, 3), 0)
  assert.equal(menuMove('ArrowUp', 0, 3), 2)
  assert.equal(menuMove('ArrowUp', 2, 3), 1)
  assert.equal(menuMove('Home', 2, 3), 0)
  assert.equal(menuMove('End', 0, 3), 2)
})

test('from nowhere, down starts at the top and up at the bottom', () => {
  assert.equal(menuMove('ArrowDown', -1, 3), 0)
  assert.equal(menuMove('ArrowUp', -1, 3), 2)
})

test('other keys, and an empty menu, move nothing', () => {
  assert.equal(menuMove('a', 0, 3), null)
  assert.equal(menuMove('Enter', 0, 3), null)
  assert.equal(menuMove('ArrowDown', 0, 0), null)
})

const ran: string[] = []
const items = (...ids: string[]): MenuItem[] => ids.map((id) => ({ id, label: id, run: () => void ran.push(id) }))

/** An open menu of these, with the focus on the one named. */
function opened(on: string, ...ids: string[]) {
  ran.length = 0
  const menu = createMenu({ label: 'More' })
  const element = menu.element as unknown as FakeElement
  fake.document.body.append(element)
  // Once it is on the page, as the app has it: items given before that are made again.
  menu.update(items(...ids))
  const [button, list] = element.children as [FakeElement, FakeElement]
  button.click()
  const row = (id: string) => list.children.find((node) => node.textContent === id)!
  // As a browser does, where the fake does not: a node that leaves or changes place loses the focus.
  const insert = list.insertBefore.bind(list)
  list.insertBefore = (node: FakeElement, before: FakeElement | null) => {
    if (node.parent && node.contains(fake.document.activeElement)) fake.document.activeElement = fake.document.body
    insert(node, before)
  }
  row(on).focus()
  return { menu, button, list, row, update: (...next: string[]) => menu.update(items(...next)) }
}

test('when the focused item goes, the focus goes to the menu itself and not to its neighbour', () => {
  for (const next of [['restart', 'resume', 'stop'], ['restart', 'stop'], []]) {
    const it = opened('suspend', 'restart', 'suspend', 'stop')
    it.update(...next)
    assert.ok(fake.document.activeElement === it.list, next.join())
    assert.equal(it.list.tabIndex, -1)
    assert.equal(it.list.getAttribute('role'), 'menu')
  }
})

test('on the menu itself a space and Enter do nothing, the arrows go to an end and Escape closes', () => {
  const it = opened('suspend', 'restart', 'suspend', 'stop')
  // On an item a space is still the item's own press.
  assert.equal(it.row('suspend').dispatch('keydown', { key: ' ' }).defaultPrevented, false)
  it.update('restart', 'resume', 'stop')
  for (const key of [' ', 'Enter']) {
    const event = it.list.dispatch('keydown', { key })
    // Nor does the space scroll the page.
    assert.equal(event.defaultPrevented, key === ' ', key)
    assert.ok(fake.document.activeElement === it.list, key)
  }
  assert.deepEqual(ran, [])
  it.list.dispatch('keydown', { key: 'ArrowDown' })
  assert.ok(fake.document.activeElement === it.row('restart'))
  it.list.focus()
  it.list.dispatch('keydown', { key: 'ArrowUp' })
  assert.ok(fake.document.activeElement === it.row('stop'))
  it.list.focus()
  it.list.dispatch('keydown', { key: 'Escape' })
  assert.equal(it.list.hidden, true)
  assert.ok(fake.document.activeElement === it.button)
})

test('an item that stays keeps the focus, though it changes place', () => {
  const it = opened('stop', 'external', 'suspend', 'stop')
  const stop = it.row('stop')
  it.update('stop', 'reset')
  assert.ok(fake.document.activeElement === stop)
})

test('a menu redrawn while the focus is elsewhere leaves it there', () => {
  const it = opened('suspend', 'suspend', 'stop')
  it.button.focus()
  it.update('resume', 'stop')
  assert.ok(fake.document.activeElement === it.button)
})
