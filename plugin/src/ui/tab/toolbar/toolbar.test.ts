import { afterEach, assert, beforeEach, test } from 'orca/testing'
import { useFakeDocument, type FakeElement } from '../../testing/fake-dom.ts'
import { space } from '../../testing/snapshots.ts'
import { createMenu, type MenuItem } from '../../view/elements/menu.ts'
import { createToolbar } from './toolbar.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

const item = (id: string): MenuItem => ({ id, label: id, run() {} })
const all = { project: [item('sync')], clipboard: [item('send'), item('fetch')], sendKeys: [item('ctrl-w')] }
const app = space('app', { name: 'My app' })

function setUp() {
  const menus = {
    project: createMenu({ label: 'Project' }),
    clipboard: createMenu({ label: 'Clipboard' }),
    sendKeys: createMenu({ label: 'Send keys' }),
    more: createMenu({ label: 'More' })
  }
  const toolbar = createToolbar({
    project: menus.project,
    clipboard: menus.clipboard,
    sendKeys: menus.sendKeys,
    more: menus.more.element
  })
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
    project: part(menus.project),
    clipboard: part(menus.clipboard),
    sendKeys: part(menus.sendKeys),
    more: part(menus.more)
  }
}

const focus = () => fake.document.activeElement

test('it names the Space and says its status', () => {
  const t = setUp()
  t.toolbar.update(app, all)
  assert.equal(t.element.hidden, false)
  assert.equal(t.name().textContent, 'My app')
  assert.equal(t.name().title, 'My app')
  assert.equal(t.status().textContent, 'Running')
  assert.equal(t.status().dataset.tone, 'running')
  t.toolbar.update(space('app', { status: { kind: 'stopped' } }), all)
  assert.equal(t.status().textContent, 'Off')
  assert.equal(t.status().dataset.tone, 'stopped')
})

test('with no Space there is no toolbar', () => {
  const t = setUp()
  t.toolbar.update(app, all)
  t.clipboard.button.click()
  t.toolbar.update(null, all)
  assert.equal(t.element.hidden, true)
  assert.equal(t.clipboard.list.hidden, true)
})

test('each button is there only while its menu has items', () => {
  const t = setUp()
  t.toolbar.update(app, all)
  assert.deepEqual([t.clipboard.root.hidden, t.sendKeys.root.hidden], [false, false])
  assert.deepEqual(t.clipboard.list.children.map((row) => row.children[0]!.textContent), ['send', 'fetch'])
  t.toolbar.update(app, { ...all, clipboard: [] })
  assert.deepEqual([t.clipboard.root.hidden, t.sendKeys.root.hidden], [true, false])
})

test('a new Snapshot leaves an open menu open, with the focus where it was', () => {
  const t = setUp()
  t.toolbar.update(app, all)
  t.clipboard.button.click()
  const second = t.clipboard.list.children[1]!
  second.focus()
  t.toolbar.update(space('app', { status: { kind: 'stopped' } }), all)
  assert.equal(t.clipboard.list.hidden, false)
  assert.equal(focus(), second)
})

test('a menu that loses its items closes, and the computer’s name takes the focus', () => {
  const t = setUp()
  t.toolbar.update(app, all)
  t.clipboard.button.click()
  t.toolbar.update(app, { ...all, clipboard: [] })
  assert.equal(t.clipboard.list.hidden, true)
  assert.ok(focus() === t.name())
  assert.equal(t.name().tabIndex, -1)
})

test('the name and status are kept together, apart from the menus', () => {
  const t = setUp()
  const [title, menus] = t.element.children as [FakeElement, FakeElement]
  assert.deepEqual(title.children.map((node) => node.className), ['pk-tab-name', 'pk-tab-status'])
  assert.equal(menus.className, 'pk-tab-menus')
  assert.equal(menus.children.length, 4)
})

test('Project stands first, and has no button without items', () => {
  const t = setUp()
  const [, menus] = t.element.children as [FakeElement, FakeElement]
  assert.ok(menus.children[0] === t.project.root)
  t.toolbar.update(app, all)
  assert.equal(t.project.root.hidden, false)
  t.toolbar.update(app, { ...all, project: [] })
  assert.equal(t.project.root.hidden, true)
})

test('a menu open for one Space closes when another is shown, and gives its button no focus', () => {
  const t = setUp()
  t.toolbar.update(app, all)
  t.clipboard.button.click()
  t.toolbar.update(space('docs'), all)
  assert.equal(t.clipboard.list.hidden, true)
  assert.notEqual(focus(), t.clipboard.button)
})

test('a closed menu’s button that goes while it has the focus sends it to the computer’s name', () => {
  const t = setUp()
  t.toolbar.update(app, all)
  t.clipboard.button.focus()
  t.toolbar.update(app, { ...all, clipboard: [] })
  assert.ok(focus() === t.name())
})
