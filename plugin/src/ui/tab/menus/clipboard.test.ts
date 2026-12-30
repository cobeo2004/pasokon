import { afterEach, assert, beforeEach, test } from 'orca/testing'
import type { Result } from '../../../protocol.ts'
import { done, errorText } from '../../core/result.ts'
import { settle } from '../../testing/fake-clock.ts'
import { useFakeDocument } from '../../testing/fake-dom.ts'
import { humanLease, space } from '../../testing/snapshots.ts'
import type { Surface } from '../../view/surface/surface.ts'
import { createClipboard } from './clipboard.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

const app = space('app', { lease: humanLease() })
const docs = space('docs', { lease: humanLease() })

function setUp() {
  const requests: [string, unknown][] = []
  const answers: { ok: (value: Result<unknown>) => void; broke: (error: Error) => void }[] = []
  const told: unknown[][] = []
  let focused = 0
  const surface = {
    space: app,
    controlling: true,
    ready: true,
    busy: null,
    store: { lost: false },
    canvas: { focus: () => void focused++ },
    request: (name: string, input: unknown) => {
      requests.push([name, input])
      return new Promise((ok, broke) => answers.push({ ok, broke }))
    }
  }
  const clipboard = createClipboard(surface as unknown as Surface, {
    starting: (spaceId) => void told.push(['starting', spaceId]),
    ended: (spaceId, outcome) => void told.push(['ended', spaceId, outcome])
  })
  return {
    surface,
    requests,
    answers,
    told,
    focused: () => focused,
    items: () => clipboard.items(surface.space),
    reasons: () => clipboard.items(surface.space).map((item) => item.disabled ?? null)
  }
}

test('choosing sends one request for the shown Space, and typing goes on in the canvas', () => {
  const c = setUp()
  c.items()[0]!.run()
  assert.deepEqual(c.requests, [['clipboard.send', { spaceId: 'app' }]])
  assert.equal(c.focused(), 1)
  assert.deepEqual(c.told, [['starting', 'app']])
  c.answers[0]!.ok(done({ bytes: 1 }))
  c.items()[1]!.run()
  assert.equal(c.requests[1]![0], 'clipboard.fetch')
})

test('while one runs both say Working…, and its answer is told for its Space', async () => {
  const c = setUp()
  c.items()[1]!.run()
  assert.deepEqual(c.reasons(), ['Working…', 'Working…'])
  c.answers[0]!.ok(done({ bytes: 5 }))
  await settle()
  assert.deepEqual(c.reasons(), [null, null])
  assert.deepEqual(c.told.at(-1), ['ended', 'app', { text: 'Copied', failed: false }])
})

test('a request that breaks is told as a failure, and frees the items', async () => {
  const c = setUp()
  c.items()[0]!.run()
  c.answers[0]!.broke(new Error('the bridge is gone'))
  await settle()
  assert.deepEqual(c.told.at(-1), ['ended', 'app', { text: errorText('backend_failed'), failed: true }])
  assert.deepEqual(c.reasons(), [null, null])
})

test('what runs on one computer does not hold the items of another', async () => {
  const c = setUp()
  c.items()[0]!.run()
  c.surface.space = docs
  assert.deepEqual(c.reasons(), [null, null])
  c.items()[0]!.run()
  c.answers[0]!.ok(done({ bytes: 1 }))
  await settle()
  assert.deepEqual(c.reasons(), ['Working…', 'Working…'], 'this one is still running')
  c.surface.space = app
  assert.deepEqual(c.reasons(), [null, null])
})
