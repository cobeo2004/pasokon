import { afterEach, assert, mountWorker, test, type TestWorker } from 'orca/testing'
import activate, { deactivate } from './worker.ts'
import type { KeylessWorker } from '../src/ui/testing/keyless-worker.ts'
import { start, stopWorker, withPageKey, withPanelIds } from './worker/rig.ts'

afterEach(stopWorker)

/** The worker a test mounts by itself, without `start`. */
let worker: TestWorker | undefined
afterEach(() => {
  worker?.deactivate()
  worker = undefined
})

test('fixture.act ends a viewer, and its heartbeat then answers gone', async () => {
  const f = await start()
  const viewerId = await f.open()
  await f.w.request('fixture.act', { do: 'end', why: 'sidecar_lost' })
  assert.deepEqual(f.ended().map((e) => [e.viewerId, e.why]), [[viewerId, 'sidecar_lost']])
  const beat = await f.w.request('viewer.heartbeat', { viewerId, lastSeq: 0, needKey: false })
  assert.equal(beat.viewer, 'gone')
  const count = f.frames().length
  await f.clock.advance(1000)
  assert.equal(f.frames().length, count)
})

const ask = (w: KeylessWorker, takeOver: boolean, panel: 'panel' | 'tab' = 'tab') =>
  w.request('viewer.open', { spaceId: 'app', profile: 'tab', codecs: ['h264'], takeOver }, { panel })
const idOf = (answer: Awaited<ReturnType<typeof ask>>) => {
  assert.ok(answer.ok)
  return answer.value.viewerId
}

test('opening a viewer from another surface displaces the first, and only that surface is told', async () => {
  const f = await start()
  const first = idOf(await ask(f.w, true, 'panel'))
  const second = idOf(await ask(f.w, true, 'tab'))
  assert.notEqual(first, second)
  assert.deepEqual(f.ended().map((e) => [e.viewerId, e.why]), [[first, 'displaced']])
  assert.equal(f.w.posts.find((p) => p.event === 'viewer.ended')!.panel, 'panel')
})

test('an open replaces a viewer of its own surface without a word, whatever takeOver says', async () => {
  const f = await start()
  for (const takeOver of [true, false]) {
    const first = idOf(await ask(f.w, true, 'panel'))
    const second = idOf(await ask(f.w, takeOver, 'panel'))
    assert.notEqual(first, second)
    const beat = await f.w.request('viewer.heartbeat', { viewerId: first, lastSeq: 0, needKey: false }, { panel: 'panel' })
    assert.equal(beat.viewer, 'gone')
  }
  assert.deepEqual(f.ended(), [])
})

test('an open that does not take over is refused while another surface is live', async () => {
  const f = await start()
  const first = idOf(await ask(f.w, true, 'panel'))
  const refused = await ask(f.w, false, 'tab')
  assert.equal(!refused.ok && refused.error.code, 'viewer_elsewhere')
  assert.deepEqual(f.ended(), [])
  const beat = await f.w.request('viewer.heartbeat', { viewerId: first, lastSeq: 0, needKey: false }, { panel: 'panel' })
  assert.equal(beat.viewer, 'live')
})

test('the slot is claimed as it is asked for: of two surfaces opening at once, one is let in', async () => {
  const f = await start()
  const [a, b] = await Promise.all([ask(f.w, false, 'panel'), ask(f.w, false, 'tab')])
  assert.deepEqual([a.ok, b.ok], [true, false])
})

test('a viewer silent for viewerSilenceMs does not hold the slot', async () => {
  let at = 1000
  // No timer runs, so nothing but the open itself can notice the silence.
  worker = await mountWorker({
    default: (orca) => activate(withPageKey(withPanelIds(orca)), { now: () => at, setTimer: () => () => {} }),
    deactivate
  })
  const w = worker as KeylessWorker
  assert.ok((await ask(w, false, 'panel')).ok)
  at += 6999
  assert.equal((await ask(w, false, 'tab')).ok, false)
  at += 1
  assert.ok((await ask(w, false, 'tab')).ok)
  const whys = worker.posts.filter((p) => p.event === 'viewer.ended').map((p) => (p.payload as { why: string }).why)
  assert.deepEqual(whys, ['timed_out'])
})

test('closing frees the slot, closing again is ok, and a refused open claims nothing', async () => {
  const f = await start()
  const first = idOf(await ask(f.w, true, 'panel'))
  assert.ok((await f.w.request('viewer.close', { viewerId: first })).ok)
  assert.ok((await f.w.request('viewer.close', { viewerId: first })).ok)
  await f.w.request('fixture.set', { name: 'status-stopped' })
  const down = await ask(f.w, true, 'panel')
  assert.equal(!down.ok && down.error.code, 'space_not_running')
  await f.w.request('fixture.set', { name: 'status-running' })
  assert.ok((await ask(f.w, false, 'tab')).ok)
})
