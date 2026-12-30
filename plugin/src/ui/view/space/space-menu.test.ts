import { afterEach, assert, beforeEach, test } from 'orca/testing'
import type { Result, Space } from '../../../protocol.ts'
import { done, fail } from '../../core/result.ts'
import { useFakeDocument, type FakeElement } from '../../testing/fake-dom.ts'
import { settle } from '../../testing/fake-clock.ts'
import { space } from '../../testing/snapshots.ts'
import type { MenuItem } from '../elements/menu.ts'
import type { Surface } from '../surface.ts'
import { createSpaceMenu } from './space-menu.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

/** A surface whose requests a test answers by hand, and the menu placed on a page. */
function setUp({ remove = true, on = space('app') as Space | null, lead = undefined as (() => MenuItem[]) | undefined } = {}) {
  const calls: [string, unknown][] = []
  const waiting: ((answer: Result<unknown>) => void)[] = []
  const opened: string[] = []
  const surface = {
    document: fake.document,
    store: { lost: false },
    externalOpened: false,
    request: (name: string, input: unknown) => {
      calls.push([name, input])
      return new Promise((resolve) => waiting.push(resolve as (answer: Result<unknown>) => void))
    },
    openExternal: (url: string) => {
      opened.push(url)
      return Promise.resolve({ opened: true })
    }
  }
  const made = createSpaceMenu(surface as unknown as Surface, { remove, lead })
  const menu = made.menu as unknown as FakeElement
  const question = made.question as unknown as FakeElement
  const failure = made.failure as unknown as FakeElement
  fake.document.body.append(menu, question, failure)
  made.update(on)

  const [button, list] = menu.children as [FakeElement, FakeElement]
  const items = () =>
    list.children.map((item) => {
      const [label, note] = item.children as [FakeElement, FakeElement]
      return { node: item, label: label.textContent, off: item.getAttribute('aria-disabled') === 'true', note: note.textContent }
    })
  return {
    made,
    surface,
    calls,
    waiting,
    /** What was asked of the Space itself, leaving out the external viewer's address. */
    ran: () => calls.filter(([name]) => name === 'space.run').map(([, input]) => input),
    opened,
    menu,
    question,
    failure,
    button,
    list,
    items,
    labels: () => items().map((item) => item.label),
    /** Opens the menu if it is closed, and presses the item of this name. */
    choose(label: string) {
      if (list.hidden) button.click()
      const found = items().find((item) => item.label === label)
      assert.ok(found, `there is no item ${label}`)
      found.node.click()
    },
    /** The question's text, or null while none is asked. */
    asked: () => (question.hidden ? null : question.children[0]!.textContent),
    say(yes: boolean) {
      const buttons = question.children[1]!.children
      buttons[yes ? 1 : 0]!.click()
    },
    async answer(value: Result<unknown>) {
      waiting.shift()!(value)
      await settle()
    }
  }
}

test('the menu, the question and the failure line are separate, for a surface to place', () => {
  const { menu, question, failure } = setUp()
  for (const [a, b] of [[menu, question], [menu, failure], [question, failure]] as const) {
    assert.ok(!a.contains(b) && !b.contains(a))
  }
  assert.equal(failure.getAttribute('aria-live'), 'polite')
})

test('Delete is there only for a surface that asks for it', () => {
  assert.deepEqual(setUp({ remove: true }).labels().at(-1), 'Delete…')
  assert.ok(!setUp({ remove: false }).labels().includes('Delete…'))
})

test('an operation goes to the Space, and its refusal shows until the next press', async () => {
  const menu = setUp()
  menu.choose('Suspend')
  assert.deepEqual(menu.ran(), [{ spaceId: 'app', op: 'suspend' }])
  menu.waiting.shift() // the address, still on its way
  await menu.answer(fail('backend_failed', 'Docker is not running.'))
  assert.equal(menu.failure.textContent, 'Docker is not running.')
  menu.choose('Restart')
  assert.equal(menu.failure.textContent, '')
})

test('Stop asks first, and only Yes sends it', () => {
  const menu = setUp()
  menu.choose('Stop…')
  assert.ok(menu.asked()?.startsWith('Stop app? '))
  menu.say(false)
  assert.deepEqual(menu.ran(), [])
  menu.choose('Stop…')
  menu.say(true)
  assert.deepEqual(menu.ran(), [{ spaceId: 'app', op: 'stop' }])
})

test('a question replacing another is still withdrawn with its Space', () => {
  const menu = setUp()
  menu.choose('Reset…')
  menu.choose('Delete…')
  assert.equal(menu.asked(), 'Delete app? Its files are gone for good.')
  menu.made.update(space('docs'))
  assert.equal(menu.asked(), null)
})

test('while contact is lost every item is off, and an open question is withdrawn', () => {
  const menu = setUp()
  menu.choose('Delete…')
  menu.surface.store.lost = true
  menu.made.update(space('app'))
  assert.equal(menu.asked(), null)
  assert.deepEqual([...new Set(menu.items().map((item) => `${item.off} ${item.note}`))], ['true Lost contact'])
  menu.choose('Suspend')
  assert.deepEqual(menu.ran(), [])
})

test('opening the menu without contact asks for no address', () => {
  const menu = setUp({ on: null })
  menu.surface.store.lost = true
  menu.made.update(space('app'))
  menu.button.click()
  assert.equal(menu.calls.length, 0)
})

test('another button reports through the same press: the latest one says what failed', async () => {
  const menu = setUp()
  let first: (value: Result<null>) => void = () => {}
  void menu.made.press('app', new Promise((resolve) => (first = resolve)))
  void menu.made.press('app', Promise.resolve(fail('no_local_workspace', 'Open a workspace first.')))
  await settle()
  assert.equal(menu.failure.textContent, 'Open a workspace first.')
  first(fail('backend_failed', 'An old refusal.'))
  await settle()
  assert.equal(menu.failure.textContent, 'Open a workspace first.')
  await menu.made.press('app', Promise.resolve(done(null)))
  assert.equal(menu.failure.textContent, '')
  await menu.made.press('app', Promise.reject(new Error('gone')))
  assert.equal(menu.failure.textContent, 'Something went wrong with this computer.')
})

test('the failure belongs to its Space', async () => {
  const menu = setUp()
  await menu.made.press('app', Promise.resolve(fail('backend_failed', 'Broke.')))
  menu.made.update(space('docs'))
  assert.equal(menu.failure.textContent, '')
  menu.made.update(space('app'))
  assert.equal(menu.failure.textContent, '')
})

test('the external viewer is asked for as the menu opens, and opened by the press itself', async () => {
  const menu = setUp()
  assert.equal(menu.calls.length, 0)
  menu.button.click()
  assert.deepEqual(menu.calls, [['external.prepare', { spaceId: 'app' }]])
  assert.equal(menu.items()[0]!.note, 'Preparing…')
  await menu.answer(done({ url: 'http://127.0.0.1:9/x/one/', expiresAt: Date.now() + 60_000 }))
  menu.items()[0]!.node.click()
  assert.deepEqual(menu.opened, ['http://127.0.0.1:9/x/one/']) // before anything was awaited
  await settle()
  assert.equal(menu.surface.externalOpened, true)
})

const address = () => done({ url: 'http://127.0.0.1:9/x/one/', expiresAt: Date.now() + 60_000 })

test('a browser that Orca did not open is said, and nothing counts as opened', async () => {
  for (const openExternal of [() => Promise.resolve({ opened: false }), () => Promise.reject(new Error('refused'))]) {
    const menu = setUp()
    menu.surface.openExternal = openExternal
    menu.button.click()
    await menu.answer(address())
    menu.items()[0]!.node.click()
    await settle()
    assert.equal(menu.failure.textContent, "Couldn't open the browser.")
    assert.equal(menu.surface.externalOpened, false)
  }
})

test('an address is forgotten when its Space stops running, or another is shown', async () => {
  const running = space('app')
  for (const away of [space('app', { status: { kind: 'busy', op: 'restarting' } }), space('docs')]) {
    const menu = setUp()
    menu.button.click()
    await menu.answer(address())
    menu.button.click() // closed again
    menu.made.update(away)
    menu.made.update(running)
    menu.button.click()
    assert.equal(menu.calls.filter(([name]) => name === 'external.prepare').length, 2)
    assert.equal(menu.items()[0]!.note, 'Preparing…')
  }
})

test('a menu open for one Space closes when another is shown', () => {
  const menu = setUp()
  menu.button.click()
  menu.made.update(space('docs'))
  assert.equal(menu.list.hidden, true)
  menu.made.update(null)
  assert.deepEqual(menu.labels(), [])
})

const leadItem = (label: string, run = () => {}): MenuItem => ({ id: label, label, run })

test("a surface's own items come first, and without them the menu is as it was", () => {
  const own = ['Open External Viewer', 'Restart', 'Suspend', 'Stop…', 'Reset…']
  assert.deepEqual(setUp({ remove: false }).labels(), own)
  const lead = () => [leadItem('Send my clipboard'), leadItem('Ctrl+W')]
  assert.deepEqual(setUp({ remove: false, lead }).labels(), ['Send my clipboard', 'Ctrl+W', ...own])
})

test("a surface's own item runs its own press, and nothing goes to the Space", () => {
  let pressed = 0
  const menu = setUp({ lead: () => [leadItem('Ctrl+W', () => void pressed++)] })
  menu.choose('Ctrl+W')
  assert.equal(pressed, 1)
  assert.deepEqual(menu.ran(), [])
})

test('items that come and go above those of an open menu leave the focus where it was', () => {
  let lead: MenuItem[] = []
  const menu = setUp({ lead: () => lead })
  // As a browser does, where the fake does not: a node that changes place loses the focus.
  const insert = menu.list.insertBefore.bind(menu.list)
  menu.list.insertBefore = (node: FakeElement, before: FakeElement | null) => {
    if (node.parent && node.contains(fake.document.activeElement)) fake.document.activeElement = fake.document.body
    insert(node, before)
  }
  menu.button.click()
  const restart = menu.items()[1]!.node
  restart.focus()
  lead = [leadItem('Ctrl+W'), leadItem('Ctrl+T')]
  menu.made.update(space('app'))
  assert.equal(fake.document.activeElement, restart)
  lead = []
  menu.made.update(space('app'))
  assert.equal(fake.document.activeElement, restart)
})
