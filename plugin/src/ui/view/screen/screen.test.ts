import { afterEach, assert, beforeEach, test } from 'orca/testing'
import type { Result, Space, SpaceStatus } from '../../../protocol.ts'
import { done, fail } from '../../core/result.ts'
import { useFakeDocument, type FakeElement } from '../../testing/fake-dom.ts'
import { fakeClock, settle } from '../../testing/fake-clock.ts'
import { remoteSpace, space } from '../../testing/snapshots.ts'
import type { Surface } from '../surface/surface.ts'
import { createScreen } from './screen.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

/** A screen over a paused Space, with Resume and Stop…; a test answers its requests by hand. */
function setUp(options: Partial<Parameters<typeof createScreen>[1]> = {}) {
  let changed = () => {}
  const asked: [string, unknown][] = []
  const quiet = fake.document.createElement('h2')
  const waiting: ((answer: Result<unknown> | Promise<never>) => void)[] = []
  const clock = fakeClock()
  const cancels: (() => void)[] = []
  const view = fake.document.defaultView
  view.setTimeout = ((run: () => void, ms: number) => cancels.push(clock.setTimer(run, ms)) - 1) as never
  view.clearTimeout = ((timer: number) => cancels[timer]?.()) as never
  /** The computers of the Snapshot, on show or not. */
  const known = new Map<string, Space>()
  const surface = {
    document: fake.document,
    kind: 'panel',
    canvas: fake.document.createElement('canvas'),
    store: {
      lost: false,
      snapshot: {
        health: { state: 'ok' },
        get spaces() {
          return [...known.values()]
        }
      }
    },
    space: space('app', { status: { kind: 'suspended', why: 'person' } }),
    viewer: { kind: 'closed' },
    busy: null,
    controlling: false,
    inputError: null,
    idleMinutes: 30,
    request: (name: string, input: unknown) => (asked.push([name, input]), new Promise((resolve) => waiting.push(resolve))),
    onChange: (run: () => void) => ((changed = run), () => {}),
    onAgent: () => (listening++, () => void listening--)
  }
  known.set('app', surface.space)
  let listening = 0
  const screen = createScreen(surface as unknown as Surface, { rest: () => quiet.focus(), ...options })
  const element = screen.element as unknown as FakeElement
  fake.document.body.append(element, quiet)
  const buttonNamed = (label: string) => element.all((node) => node.textContent === label && node.tagName === 'button')[0]!
  const overlay = () => element.all((node) => node.className === 'pk-overlay')[0]!
  const said = () => element.all((node) => node.getAttribute('role') === 'alert' && node.className === 'pk-error')[0]!
  return {
    quiet,
    asked,
    clock,
    button: buttonNamed,
    show(next: Parameters<typeof space>[1]) {
      surface.space = space('app', next)
      known.set('app', surface.space)
      changed()
    },
    /** Another computer on show, or a new state of one, as a Snapshot brings it. */
    become(next: Space) {
      surface.space = next
      known.set(next.id, next)
      surface.viewer = { kind: 'live' }
      changed()
    },
    /** A Snapshot brings a new state of a computer that is not on show, or no longer has it. */
    elsewhere(id: string, next: Space | null) {
      if (next) known.set(id, next)
      else known.delete(id)
      changed()
    },
    press: (label: string) => buttonNamed(label).dispatch('click', { detail: 0 }),
    /** What lies over the picture, or null while nothing does. */
    over: () => (overlay().hidden ? null : element.all((node) => node.className.split(' ').includes('pk-overlay-text'))[0]!.textContent),
    buttons: () => element.all((node) => node.className === 'pk-actions')[0]!.children.map((node) => node.textContent),
    async reply(answer: Result<unknown>) {
      waiting.shift()!(answer)
      await settle()
    },
    said: () => (said().hidden ? '' : said().textContent),
    dispose: screen.dispose,
    listening: () => listening,
    async resume(answer: Result<unknown> | Promise<never>) {
      const [button] = element.all((node) => node.textContent === 'Resume' && node.tagName === 'button')
      button!.dispatch('click', { detail: 0 })
      waiting.shift()!(answer)
      await settle()
    }
  }
}

test('a refusal is said over the picture, unless the surface takes it over', async () => {
  const offered: [string, string, string][] = []
  const screen = setUp({
    onRefused: (spaceId, op, error) => {
      offered.push([spaceId, op, error.code])
      return error.code === 'not_enough_memory'
    }
  })
  await screen.resume(fail('not_enough_memory', 'Needs 2 GB more.'))
  assert.deepEqual([offered, screen.said()], [[['app', 'resume', 'not_enough_memory']], ''])
  await screen.resume(fail('backend_failed', 'Broke.'))
  assert.equal(screen.said(), 'Broke.')
  await screen.resume(done(null))
  assert.equal(screen.said(), '')
})

test('without the option every refusal is said, a request that never got there included', async () => {
  const plain = setUp()
  await plain.resume(fail('space_limit_reached', 'Full.'))
  assert.equal(plain.said(), 'Full.')
  await plain.resume(Promise.reject(new Error('gone')))
  assert.equal(plain.said(), 'Something went wrong with this computer.')
})

test("disposing the screen stops listening for the agent's actions", () => {
  const screen = setUp()
  assert.equal(screen.listening(), 1)
  screen.dispose()
  assert.equal(screen.listening(), 0)
})

test('the Stop question, withdrawn as the computer changes status, leaves the focus where the page rests it', () => {
  const screen = setUp()
  screen.button('Stop').dispatch('click', { detail: 0 })
  assert.ok(fake.document.activeElement?.textContent === 'Cancel')
  screen.show({ status: { kind: 'stopped' } })
  assert.ok(fake.document.activeElement === screen.quiet)
})

/** A screen over a remote computer that failed, with its picture ready once it runs. */
function remote() {
  const screen = setUp()
  const show = (status: SpaceStatus) => screen.become(remoteSpace('app', { status }))
  const failed = (message: string) => show({ kind: 'failed', message })
  failed('The computer is not answering.')
  return { ...screen, showStatus: show, failed }
}

const UNANSWERED = 'The computer is not answering.'
const down = (id: string) => remoteSpace(id, { status: { kind: 'failed', message: UNANSWERED } })
const busy = (id: string) => remoteSpace(id, { status: { kind: 'busy', op: 'starting' } })
/** What the sentence over the picture and its buttons read. */
const drawn = (screen: ReturnType<typeof remote>) => [screen.over(), screen.buttons()]
const WAITS = [UNANSWERED, ['Connecting…']]
const BACK = [UNANSWERED, ['Connect again']]

test('Connect again sends one start, and busy takes over from the pending word with no other text', async () => {
  const screen = remote()
  screen.press('Connect again')
  assert.deepEqual(screen.asked, [['space.run', { spaceId: 'app', op: 'start' }]])
  assert.equal(screen.over(), 'The computer is not answering.')
  assert.deepEqual(screen.buttons(), ['Connecting…'])
  screen.press('Connecting…')
  assert.equal(screen.asked.length, 1)
  // The stand-in posts the new status before it answers.
  screen.showStatus({ kind: 'busy', op: 'starting' })
  assert.deepEqual([screen.over(), screen.buttons()], ['Connecting…', []])
  await screen.reply(done(null))
  assert.deepEqual([screen.over(), screen.buttons()], ['Connecting…', []])
  screen.failed('The computer refused the token.')
  assert.deepEqual([screen.over(), screen.buttons()], ['The computer refused the token.', ['Connect again']])
})

test('a remote computer that recovers by itself shows the picture with no press', () => {
  const screen = remote()
  screen.showStatus({ kind: 'running' })
  assert.deepEqual([screen.over(), screen.asked], [null, []])
})

test('a start refused at once still reads Connecting…, and is off, until a second from the press', async () => {
  const screen = remote()
  screen.press('Connect again')
  await screen.clock.advance(70)
  await screen.reply(done(null))
  await screen.clock.advance(929)
  assert.deepEqual(drawn(screen), WAITS)
  screen.press('Connecting…')
  assert.equal(screen.asked.length, 1)
  await screen.clock.advance(1)
  assert.deepEqual(drawn(screen), BACK)
  screen.press('Connect again')
  assert.equal(screen.asked.length, 2)
})

test('an answer later than a second keeps the word until it comes', async () => {
  const screen = remote()
  screen.press('Connect again')
  await screen.clock.advance(1500)
  assert.deepEqual(drawn(screen), WAITS)
  await screen.reply(done(null))
  assert.deepEqual(drawn(screen), BACK)
})

for (const [what, next] of Object.entries({ busy: busy('app'), running: remoteSpace('app'), gone: null })) {
  test(`a Snapshot that shows it ${what} wins at once: a failure after that is not held`, async () => {
    for (const onShow of [true, false]) {
      const screen = remote()
      screen.press('Connect again')
      await screen.reply(done(null))
      if (!onShow) screen.become(down('web'))
      if (onShow && next) screen.become(next)
      else screen.elsewhere('app', next)
      screen.become(down('app'))
      assert.deepEqual(drawn(screen), BACK)
    }
  })
}

test('the second is the pressed computer’s own: another on show is not touched', async () => {
  const screen = remote()
  screen.press('Connect again')
  await screen.reply(done(null))
  screen.become(down('web'))
  assert.deepEqual(drawn(screen), BACK)
  screen.become(down('app'))
  assert.deepEqual(drawn(screen), WAITS)
})

test('a Docker start has its button back with the answer', async () => {
  const screen = setUp()
  screen.show({ status: { kind: 'stopped' } })
  screen.press('Start')
  await screen.reply(done(null))
  assert.deepEqual(screen.buttons(), ['Start'])
  assert.equal(screen.clock.pending(), 0)
})

test('disposing the screen clears the timer of a press', () => {
  const screen = remote()
  screen.press('Connect again')
  assert.equal(screen.clock.pending(), 1)
  screen.dispose()
  assert.equal(screen.clock.pending(), 0)
})
