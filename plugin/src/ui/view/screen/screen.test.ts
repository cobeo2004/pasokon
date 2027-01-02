import { afterEach, assert, beforeEach, test } from 'orca/testing'
import type { Result, Space, SpaceStatus } from '../../../protocol.ts'
import { done, fail } from '../../core/result.ts'
import { useFakeDocument, type FakeElement } from '../../testing/fake-dom.ts'
import { settle } from '../../testing/fake-clock.ts'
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
  const surface = {
    document: fake.document,
    kind: 'panel',
    canvas: fake.document.createElement('canvas'),
    store: { lost: false, snapshot: { health: { state: 'ok' } } },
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
    button: buttonNamed,
    show(next: Parameters<typeof space>[1]) {
      surface.space = space('app', next)
      changed()
    },
    /** Another computer, or a new state of one, as a Snapshot brings it. */
    become(next: Space) {
      surface.space = next
      surface.viewer = { kind: 'live' }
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
