import { afterEach, assert, beforeEach, test } from 'orca/testing'
import type { Result } from '../../../protocol.ts'
import { done, fail } from '../../core/result.ts'
import { useFakeDocument, type FakeElement } from '../../testing/fake-dom.ts'
import { settle } from '../../testing/fake-clock.ts'
import { space } from '../../testing/snapshots.ts'
import type { Surface } from '../surface/surface.ts'
import { createScreen } from './screen.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

/** A screen over a paused Space, with Resume and Stop…; a test answers its requests by hand. */
function setUp(options: Partial<Parameters<typeof createScreen>[1]> = {}) {
  let changed = () => {}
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
    request: () => new Promise((resolve) => waiting.push(resolve)),
    onChange: (run: () => void) => ((changed = run), () => {}),
    onAgent: () => (listening++, () => void listening--)
  }
  let listening = 0
  const screen = createScreen(surface as unknown as Surface, { rest: () => quiet.focus(), ...options })
  const element = screen.element as unknown as FakeElement
  fake.document.body.append(element, quiet)
  const buttonNamed = (label: string) => element.all((node) => node.textContent === label && node.tagName === 'button')[0]!
  const said = () => element.all((node) => node.getAttribute('role') === 'alert' && node.className === 'pk-error')[0]!
  return {
    quiet,
    button: buttonNamed,
    show(next: Parameters<typeof space>[1]) {
      surface.space = space('app', next)
      changed()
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
