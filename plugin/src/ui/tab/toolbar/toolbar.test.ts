import { afterEach, assert, beforeEach, test } from 'orca/testing'
import { useFakeDocument, type FakeElement } from '../../testing/fake-dom.ts'
import { space } from '../../testing/snapshots.ts'
import { createMenu, type MenuItem } from '../../view/elements/menu.ts'
import type { Arranged } from './layout.ts'
import { createToolbar } from './toolbar.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

const item = (id: string): MenuItem => ({ id, label: id, run() {} })
const wide: Arranged = { clipboard: [item('send'), item('fetch')], sendKeys: [item('ctrl-w')], lead: [] }
const narrow: Arranged = { clipboard: null, sendKeys: null, lead: [] }
const app = space('app', { name: 'My app' })

function setUp() {
  const menus = {
    clipboard: createMenu({ label: 'Clipboard' }),
    sendKeys: createMenu({ label: 'Send keys' }),
    more: createMenu({ label: 'More' })
  }
  const toolbar = createToolbar({ clipboard: menus.clipboard, sendKeys: menus.sendKeys, more: menus.more.element })
  const element = toolbar.element as unknown as FakeElement
  fake.document.body.append(element)
  const found = (className: string) => element.all((node) => node.className === className)[0]!
  const part = (menu: ReturnType<typeof createMenu>) => {
    const root = menu.element as unknown as FakeElement
    const [button, list] = root.children as [FakeElement, FakeElement]
    return { root, button, list }
  }
  return {
    toolbar,
    element,
    name: () => found('pk-tab-name'),
    status: () => found('pk-tab-status'),
    clipboard: part(menus.clipboard),
    sendKeys: part(menus.sendKeys),
    more: part(menus.more)
  }
}

const focus = () => fake.document.activeElement

test('it names the Space and says its status', () => {
  const t = setUp()
  t.toolbar.update(app, wide)
  assert.equal(t.element.hidden, false)
  assert.equal(t.name().textContent, 'My app')
  assert.equal(t.name().title, 'My app')
  assert.equal(t.status().textContent, 'Running')
  assert.equal(t.status().dataset.tone, 'running')
  t.toolbar.update(space('app', { status: { kind: 'stopped' } }), wide)
  assert.equal(t.status().textContent, 'Off')
  assert.equal(t.status().dataset.tone, 'stopped')
})

test('with no Space there is no toolbar', () => {
  const t = setUp()
  t.toolbar.update(app, wide)
  t.clipboard.button.click()
  t.toolbar.update(null, wide)
  assert.equal(t.element.hidden, true)
  assert.equal(t.clipboard.list.hidden, true)
})

test('each button is there only while its menu has items', () => {
  const t = setUp()
  t.toolbar.update(app, wide)
  assert.deepEqual([t.clipboard.root.hidden, t.sendKeys.root.hidden], [false, false])
  assert.deepEqual(t.clipboard.list.children.map((row) => row.children[0]!.textContent), ['send', 'fetch'])
  t.toolbar.update(app, { ...wide, clipboard: null })
  assert.deepEqual([t.clipboard.root.hidden, t.sendKeys.root.hidden], [true, false])
})

test('a new Snapshot leaves an open menu open, with the focus where it was', () => {
  const t = setUp()
  t.toolbar.update(app, wide)
  t.clipboard.button.click()
  const second = t.clipboard.list.children[1]!
  second.focus()
  t.toolbar.update(space('app', { status: { kind: 'stopped' } }), wide)
  assert.equal(t.clipboard.list.hidden, false)
  assert.equal(focus(), second)
})

test('a menu whose items move into More closes, and More takes the focus', () => {
  const t = setUp()
  t.toolbar.update(app, wide)
  t.sendKeys.button.click()
  t.toolbar.update(app, narrow)
  assert.equal(t.sendKeys.list.hidden, true)
  assert.equal(focus(), t.more.button)
})

test('a menu open for one Space closes when another is shown, and its button keeps the focus', () => {
  const t = setUp()
  t.toolbar.update(app, wide)
  t.clipboard.button.click()
  t.toolbar.update(space('docs'), wide)
  assert.equal(t.clipboard.list.hidden, true)
  assert.equal(focus(), t.clipboard.button)
})
