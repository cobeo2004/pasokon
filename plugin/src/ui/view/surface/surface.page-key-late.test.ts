// A picture asked for while the page key is being read: it is not asked for late, and a press that is
// refused for the key asks twice and then waits for the person.

import { assert, test } from 'orca/testing'
import { createViewerClient } from '../../core/viewer/viewer-client.ts'
import type { Request } from '../../core/state/store.ts'
import { done, fail } from '../../core/result.ts'
import { fakeClock, settle } from '../../testing/fake-clock.ts'
import { deferred, shown } from '../../testing/viewer-rig.ts'
import { createPageKeyRequest } from './page-key.ts'

const SENTENCE = 'Press it again in Pasokon.'

/** A viewer client over the page key. Its worker takes `held.worker` and no other. */
function rig(held = { worker: 'made-up-key' as string | null }) {
  const clock = fakeClock(1000)
  const reads: ReturnType<typeof deferred<string | null>>[] = []
  const opens: { spaceId: string; takeOver: boolean }[] = []
  const answers: { open: (input: { takeOver: boolean }) => unknown } = { open: () => done({ viewerId: 'v1' }) }
  const request = createPageKeyRequest({
    request: ((name: string, input: any) => {
      if (name !== 'viewer.open') return Promise.resolve(done({ rev: 1, viewer: 'live' }))
      opens.push({ spaceId: input.spaceId, takeOver: input.takeOver })
      const refused = input.pageKey !== held.worker
      return Promise.resolve(refused ? fail('not_from_page', SENTENCE) : answers.open(input))
    }) as unknown as Request,
    readPageKey: () => {
      reads.push(deferred())
      return reads.at(-1)!.promise
    }
  })
  const client = createViewerClient({
    request,
    now: clock.now,
    setTimer: clock.setTimer,
    surface: 'panel',
    codecs: async () => ['h264', 'jpeg'],
    onFrame: () => {},
    onState: () => {},
    onRev: () => {},
    onUnanswered: () => {}
  })
  return {
    clock,
    client,
    opens,
    answers,
    held,
    takeOvers: () => opens.map((open) => open.takeOver),
    reads: () => reads.length,
    /** The read that waits answers with this. */
    async read(value: string | null = held.worker) {
      reads.at(-1)!.resolve(value)
      await settle()
    },
    async press(spaceId = 'app') {
      client.open(spaceId, true)
      await settle()
    }
  }
}

test('an open that waited for the key is not sent once the view is closed', async () => {
  const it = rig()
  await it.press()
  it.client.close()
  await it.read()
  assert.deepEqual(it.opens, [])
})

test('an open that waited for the key is not sent once another computer is shown', async () => {
  const it = rig()
  await it.press('app')
  await it.press('docs')
  await it.read()
  assert.deepEqual(it.opens, [{ spaceId: 'docs', takeOver: true }])
})

test('a take-over that waited for the key goes out within 2 s of the press, and not after', async () => {
  const soon = rig()
  await soon.press()
  await soon.clock.advance(2000)
  await soon.read()
  assert.deepEqual(soon.takeOvers(), [true])

  const late = rig()
  await late.press()
  await late.clock.advance(2001)
  await late.read()
  assert.deepEqual(late.takeOvers(), [false], 'only the try that takes nothing over was sent')
})

test('an open that takes nothing over may wait as long as the key takes', async () => {
  const it = rig()
  it.client.open('app', false)
  await it.clock.advance(5000)
  await it.read()
  assert.deepEqual(it.takeOvers(), [false])
})

test('a refused take-over is not repeated once the press is old: the sentence stays', async () => {
  const it = rig()
  await it.read('made-up-old-key')
  await it.press()
  assert.equal(it.reads(), 2, 'refused, so the key is being read again')
  await it.clock.advance(2001)
  await it.read()
  assert.equal(it.opens.length, 1)
  assert.deepEqual(it.client.state, { kind: 'failed', spaceId: 'app', message: SENTENCE, stays: true })
})

test('a refused open is not repeated once the view is closed', async () => {
  const it = rig()
  await it.read('made-up-old-key')
  await it.press()
  it.client.close()
  await it.read()
  assert.equal(it.opens.length, 1)
  assert.equal(it.client.state.kind, 'closed')
})

test('one press sends at most two opens, and only another press sends more', async () => {
  const it = rig({ worker: 'made-up-never-read' })
  await it.read('made-up-old-key')
  await it.press()
  await it.read('made-up-old-key')
  assert.equal(it.opens.length, 2)
  assert.deepEqual(it.client.state, { kind: 'failed', spaceId: 'app', message: SENTENCE, stays: true })

  it.client.onSnapshot(shown(1))
  await it.clock.advance(60_000)
  it.client.contactBack()
  it.client.setVisible(false)
  it.client.setVisible(true)
  it.client.onSnapshot(shown(2))
  await it.clock.advance(60_000)
  assert.equal(it.opens.length, 2, 'nothing tries again by itself')

  await it.press()
  await it.read('made-up-old-key')
  assert.equal(it.opens.length, 4)
  assert.equal(it.client.state.kind, 'failed')
})

test('a try made while the picture is elsewhere, refused for the key, says so and stops', async () => {
  const it = rig()
  await it.read()
  it.answers.open = () => fail('viewer_elsewhere', 'elsewhere')
  it.client.onSnapshot(shown(1))
  await it.press()
  assert.equal(it.client.state.kind, 'ended')
  const before = it.opens.length

  it.held.worker = 'made-up-never-read'
  await it.clock.advance(5000)
  await it.read('made-up-old-key')
  assert.equal(it.opens.length, before + 2)
  assert.deepEqual(it.client.state, { kind: 'failed', spaceId: 'app', message: SENTENCE, stays: true })
  await it.clock.advance(60_000)
  assert.equal(it.opens.length, before + 2)
})
