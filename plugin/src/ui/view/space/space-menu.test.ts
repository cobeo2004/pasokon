import { afterEach, assert, beforeEach, test } from 'orca/testing'
import type { Result } from '../../../protocol.ts'
import { done, fail } from '../../core/result.ts'
import { useFakeDocument, type FakeElement } from '../../testing/fake-dom.ts'
import { settle } from '../../testing/fake-clock.ts'
import { agentLease, askingLease, humanLease, space } from '../../testing/snapshots.ts'
import { menuPage } from '../../testing/menu-page.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

const setUp = (options?: Parameters<typeof menuPage>[1]) => menuPage(fake.document, options)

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

test('a press with nothing to wait for does not lose a later refusal', async () => {
  const menu = setUp()
  menu.choose('Suspend')
  menu.waiting.shift() // the address, still on its way
  await menu.made.press('app', null) // as a Clipboard press does
  await menu.answer(fail('backend_failed', 'It would not suspend.'))
  assert.equal(menu.failure.textContent, 'It would not suspend.')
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

test('a viewer on its way counts as opened while the lease only went from the agent towards the person', async () => {
  const cases = [
    ['the agent asked', agentLease(1), [askingLease(2)], true],
    ['it asked, and the person took control', agentLease(1), [askingLease(2), humanLease(3)], true],
    ['the person took control', agentLease(1), [humanLease(2)], true],
    ['a request was taken', askingLease(2), [humanLease(3)], true],
    ['it was handed back', askingLease(2), [agentLease(3)], false],
    ['it was handed back and taken again', askingLease(2), [agentLease(3), humanLease(4)], false],
    ['the person handed back', humanLease(2), [agentLease(3)], false],
    ['the person handed back and took it again', humanLease(2), [agentLease(3), humanLease(4)], false]
  ] as const
  for (const [name, from, moves, counts] of cases) {
    const menu = setUp({ on: space('app', { lease: from }) })
    let opened: (answer: { opened: boolean }) => void = () => {}
    menu.surface.openExternal = () => new Promise((resolve) => (opened = resolve))
    menu.button.click()
    await menu.answer(address())
    menu.items()[0]!.node.click()
    for (const lease of moves) menu.made.update(space('app', { lease }))
    opened({ opened: true })
    await settle()
    assert.equal(menu.surface.externalOpened, counts, name)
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

test('an item that leaves from above the focused one leaves the focus where it was', () => {
  // A paused computer keeps Resume though it cannot be suspended again, so running drops the item.
  const can = { ...space('app').can, suspend: false }
  const paused = space('app', { can, status: { kind: 'suspended', why: 'idle' } })
  const menu = setUp({ on: paused })
  // As a browser does, where the fake does not: a node that changes place loses the focus.
  const insert = menu.list.insertBefore.bind(menu.list)
  menu.list.insertBefore = (node: FakeElement, before: FakeElement | null) => {
    if (node.parent && node.contains(fake.document.activeElement)) fake.document.activeElement = fake.document.body
    insert(node, before)
  }
  menu.button.click()
  const stop = menu.items().find((item) => item.label === 'Stop…')!.node
  stop.focus()
  menu.made.update(space('app', { can }))
  assert.equal(menu.labels().includes('Resume'), false)
  assert.equal(fake.document.activeElement, stop)
})

test('a question withdrawn by itself leaves the focus where the page rests it, not on More', () => {
  const menu = setUp()
  menu.choose('Reset…')
  menu.made.update(space('app', { status: { kind: 'busy', op: 'stopping' } }))
  assert.equal(menu.asked(), null)
  assert.ok(fake.document.activeElement === menu.quiet)
})

test('a question the person answers gives the focus back to More', () => {
  const menu = setUp()
  menu.choose('Reset…')
  menu.say(false)
  assert.ok(fake.document.activeElement === menu.button)
})
