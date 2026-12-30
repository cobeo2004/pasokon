import { afterEach, assert, beforeEach, test } from 'orca/testing'
import type { Result, Space } from '../../../protocol.ts'
import { done, fail } from '../../core/result.ts'
import { useFakeDocument, type FakeElement } from '../../testing/fake-dom.ts'
import { settle } from '../../testing/fake-clock.ts'
import { agentLease, askingLease, humanLease, space } from '../../testing/snapshots.ts'
import type { Surface } from '../surface.ts'
import { createSpaceMenu } from './space-menu.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

/** A surface whose requests a test answers by hand, and the menu placed on a page. */
function setUp({
  remove = true,
  on = space('app') as Space | null,
  ...options
}: { remove?: boolean; on?: Space | null } & Partial<Parameters<typeof createSpaceMenu>[1]> = {}) {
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
  const made = createSpaceMenu(surface as unknown as Surface, { remove, ...options })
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

test('Logs is in More only for a surface that shows them, and names the Space it was pressed for', () => {
  assert.ok(!setUp().labels().includes('Logs'))
  const asked: string[] = []
  const menu = setUp({ onLogs: (spaceId) => void asked.push(spaceId) })
  menu.choose('Logs')
  assert.deepEqual([asked, menu.ran()], [['app'], []])
  menu.surface.store.lost = true
  menu.made.update(space('app'))
  menu.choose('Logs')
  assert.deepEqual(asked, ['app'])
})

const paused = () => space('app', { status: { kind: 'suspended', why: 'person' } })

test('a surface can take a refusal over; one it leaves is said by the menu as before', async () => {
  const offered: [string, string, string][] = []
  const menu = setUp({
    on: paused(),
    onRefused: (spaceId, op, error) => {
      offered.push([spaceId, op, error.code])
      return error.code === 'space_limit_reached'
    }
  })
  menu.choose('Resume')
  await menu.answer(fail('space_limit_reached', 'Full.'))
  assert.deepEqual([offered, menu.failure.textContent], [[['app', 'resume', 'space_limit_reached']], ''])
  menu.choose('Resume')
  await menu.answer(fail('backend_failed', 'Broke.'))
  assert.equal(menu.failure.textContent, 'Broke.')
  assert.equal(offered.length, 2)
})

test('a refused Restart and a refused Reset are offered too, Reset after its question', async () => {
  const offered: string[] = []
  // A failed computer can be restarted and reset, and asks for no viewer address first.
  const on = space('app', { status: { kind: 'failed', message: 'x' } })
  const menu = setUp({ on, onRefused: (_spaceId, op, error) => (offered.push(`${op} ${error.code}`), true) })
  menu.choose('Restart')
  await menu.answer(fail('not_enough_memory', 'Short.'))
  menu.choose('Reset…')
  menu.say(true)
  await menu.answer(fail('space_limit_reached', 'Full.'))
  assert.deepEqual(offered, ['restart not_enough_memory', 'reset space_limit_reached'])
  assert.equal(menu.failure.textContent, '')
})

test('a refusal that another press has overtaken is offered to nobody', async () => {
  const offered: string[] = []
  const menu = setUp({ on: paused(), onRefused: (_spaceId, op) => (offered.push(op), true) })
  menu.choose('Resume')
  await menu.made.press('app', Promise.resolve(done(null)))
  await menu.answer(fail('space_limit_reached', 'Full.'))
  assert.deepEqual(offered, [])
})
