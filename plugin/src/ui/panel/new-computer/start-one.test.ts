import { afterEach, assert, beforeEach, test } from 'orca/testing'
import type { Failure, Snapshot } from '../../../protocol.ts'
import { done, fail } from '../../core/result.ts'
import type { Surface } from '../../view/surface/surface.ts'
import { useFakeDocument, type FakeElement } from '../../testing/fake-dom.ts'
import { buttons, fakeSurface, off, press, read, seen } from '../../testing/fake-surface.ts'
import { snapshot } from '../../testing/snapshots.ts'
import { createStartOne } from './start-one.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

const app = { id: 'ws-app', name: 'app', local: true }
const docs = { id: 'ws-docs', name: 'docs', local: true }

function setUp({ takes = false } = {}) {
  const host = fakeSurface(fake.document, snapshot(1, { focused: app }))
  const surface = Object.assign(host.surface as object, { space: null }) as unknown as Surface
  const started: string[] = []
  const refusals: [string, string][] = []
  const said: string[] = []
  const made = createStartOne(surface, {
    onStarted: (id) => void started.push(id),
    onRefused: (workspace, error: Failure) => (refusals.push([workspace.id, error.code]), takes),
    say: (text) => void said.push(text)
  })
  const element = made.element as unknown as FakeElement
  fake.document.body.append(element)
  made.update()
  return {
    ...host,
    made,
    element,
    started,
    refusals,
    said,
    button: () => element.all((node) => node.tagName === 'button')[0]!,
    focus(focused: Snapshot['focused']) {
      host.store.snapshot = snapshot(2, { focused })
      made.update()
    }
  }
}

const create = ['space.create', { name: 'app', workspaceId: 'ws-app', source: { kind: 'docker' } }]

test('Start one makes a Docker computer for the focused workspace, once', async () => {
  const r = setUp()
  press(r.button())
  press(r.button())
  assert.deepEqual(r.calls, [create])
  assert.deepEqual([r.button().textContent, off(r.button())], ['Creating…', true])
  await r.answer(done({ spaceId: 's1' }))
  assert.deepEqual(r.started, ['s1'])
})

test('a press that began for one workspace makes nothing for another', () => {
  const r = setUp()
  const button = r.button()
  button.dispatch('pointerdown')
  r.focus(docs)
  button.dispatch('click', { detail: 1 })
  assert.deepEqual(r.calls, [])
})

test('a refusal shows under the button, unless it is taken over', async () => {
  const r = setUp()
  press(r.button())
  await r.answer(fail('backend_failed', 'Broke.'))
  assert.deepEqual([read(r.element, 'pk-refused'), r.said], [['Broke.'], ['Broke.']])
  r.focus(docs)
  assert.deepEqual(read(r.element, 'pk-refused'), [])
  const room = setUp({ takes: true })
  press(room.button())
  await room.answer(fail('not_enough_memory', 'Not enough.'))
  assert.deepEqual(room.refusals, [['ws-app', 'not_enough_memory']])
  assert.deepEqual([read(room.element, 'pk-refused'), room.said], [[], []])
})

test('it can be asked for again from elsewhere, and says whether it worked', async () => {
  const r = setUp()
  const first = r.made.ask({ id: 'ws-app', name: 'app' })
  assert.equal(off(r.button()), true)
  await r.answer(fail('backend_failed', 'Broke.'))
  assert.equal((await first).ok, false)
  const second = r.made.ask({ id: 'ws-app', name: 'app' })
  await r.answer(done({ spaceId: 's1' }))
  assert.equal((await second).ok, true)
  assert.deepEqual(r.calls, [create, create])
})

test('it is hidden when there is nothing to offer', () => {
  const r = setUp()
  assert.equal(seen(r.element), true)
  r.focus(null)
  assert.equal(seen(r.element), false)
  assert.equal(buttons(r.element, 'Start one').length, 0)
})
