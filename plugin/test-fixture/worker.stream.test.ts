import { afterEach, assert, test } from 'orca/testing'
import { codecString } from '../src/ui/core/viewer/avc.ts'
import { createFrameGate } from '../src/ui/core/viewer/frame-gate.ts'
import { start, stopWorker } from './worker/rig.ts'

afterEach(stopWorker)

const bytesOf = (data: string) => Uint8Array.from(atob(data), (c) => c.charCodeAt(0))

test('the tab profile gets the generated clip at 12 frames a second, sent to the asking surface only', async () => {
  const f = await start()
  const viewerId = await f.open(['h264', 'jpeg'], 'tab')
  await f.watch(viewerId, 5000)
  const frames = f.frames()
  assert.ok(frames.length >= 59 && frames.length <= 61, `${frames.length} frames in 5 s`)
  assert.deepEqual(frames.map((x) => x.seq), frames.map((_, i) => i + 1))
  // A caller with no name is the panel. A broadcast would name nobody.
  assert.ok(f.w.posts.filter((p) => p.event === 'viewer.frame').every((p) => p.panel === 'panel'))
  const first = frames[0]!
  assert.deepEqual([first.codec, first.key, first.width, first.height], ['h264', true, 1280, 800])
  assert.equal(codecString(bytesOf(first.data)), 'avc1.42C028')
  assert.equal(frames.filter((x) => x.key).length, 2, 'the clip loops back to its key frame')
  const gate = createFrameGate({ viewerId, now: f.clock.now })
  assert.ok(frames.every((x) => gate.accept(x).draw))
})

test('the panel profile gets the recording at its own pace, each loop a new epoch', async () => {
  const f = await start()
  const viewerId = await f.open()
  await f.watch(viewerId, 11_000)
  const frames = f.frames()
  assert.ok(frames.length >= 84 && frames.length <= 87, `${frames.length} frames in 11 s`)
  const first = frames[0]!
  assert.deepEqual([first.codec, first.key, first.width, first.height], ['h264', true, 960, 600])
  assert.equal(codecString(bytesOf(first.data)), 'avc1.42C01F')
  const starts = frames.filter((x) => x.key)
  assert.deepEqual(starts.map((x) => x.epoch), [1, 2, 3])
  assert.deepEqual(starts.map((x) => x.seq), [1, 40, 79])
  const gate = createFrameGate({ viewerId, now: f.clock.now })
  assert.ok(frames.every((x) => gate.accept(x).draw))
})

test('switching between panel and tab changes the size, from a key frame in a new epoch', async () => {
  const f = await start()
  const viewerId = await f.open()
  await f.watch(viewerId, 500)
  for (const [profile, width] of [['tab', 1280], ['panel', 960]] as const) {
    const count = f.frames().length
    const epoch = f.frames().at(-1)!.epoch
    await f.w.request('viewer.setProfile', { viewerId, profile })
    await f.watch(viewerId, 500)
    const next = f.frames()[count]!
    assert.deepEqual([next.width, next.key, next.epoch], [width, true, epoch + 1])
  }
})

test('fixture.act skips a sequence number, and needKey brings a key frame', async () => {
  const f = await start()
  const viewerId = await f.open()
  await f.watch(viewerId, 500)
  const before = f.frames().at(-1)!.seq
  await f.w.request('fixture.act', { do: 'skip_seq' })
  await f.watch(viewerId, 200)
  assert.equal(f.frames().find((x) => x.seq > before)!.seq, before + 2)
  await f.w.request('viewer.heartbeat', { viewerId, lastSeq: before, needKey: true })
  const count = f.frames().length
  await f.watch(viewerId, 200)
  assert.equal(f.frames()[count]!.key, true)
})

test('fixture.act starts a new epoch at a key frame', async () => {
  const f = await start()
  const viewerId = await f.open()
  await f.watch(viewerId, 500)
  const count = f.frames().length
  await f.w.request('fixture.act', { do: 'new_epoch' })
  await f.watch(viewerId, 200)
  assert.deepEqual([f.frames()[count]!.epoch, f.frames()[count]!.key], [2, true])
})

test('a viewer nobody has heard from for 7 s times out', async () => {
  const f = await start()
  await f.open()
  await f.clock.advance(7500)
  assert.deepEqual(f.ended().map((e) => e.why), ['timed_out'])
})

test('fixture.act stalls the picture of this viewer and any later one, until resume', async () => {
  const f = await start()
  assert.ok((await f.w.request('fixture.act', { do: 'stall' })).ok, 'no viewer is needed')
  const viewerId = await f.open()
  await f.watch(viewerId, 9000)
  assert.equal(f.frames().length, 0)
  assert.deepEqual(f.ended(), [], 'a stalled picture is not a silent surface')
  await f.w.request('fixture.act', { do: 'resume' })
  await f.watch(viewerId, 500)
  assert.equal(f.frames()[0]!.key, true)
  await f.w.request('fixture.act', { do: 'stall' })
  await f.w.request('fixture.set', { name: 'agent-working' })
  const count = f.frames().length
  await f.watch(viewerId, 500)
  assert.ok(f.frames().length > count, 'a new scenario starts clean')
})

test('a jpeg viewer gets a still every 2 s', async () => {
  const f = await start()
  const viewerId = await f.open(['jpeg'])
  await f.watch(viewerId, 6000)
  const frames = f.frames()
  assert.ok(frames.length >= 3 && frames.length <= 4, `${frames.length}`)
  assert.ok(frames.every((x) => x.codec === 'jpeg' && x.key && x.width === 640))
})

test('the idle profile sends stills, and video comes back at a key frame in a new epoch', async () => {
  const f = await start()
  const viewerId = await f.open()
  await f.watch(viewerId, 500)
  assert.ok((await f.w.request('viewer.setProfile', { viewerId, profile: 'idle' })).ok)
  let count = f.frames().length
  await f.watch(viewerId, 4000)
  assert.ok(f.frames().slice(count).every((x) => x.codec === 'jpeg'))
  count = f.frames().length
  await f.w.request('viewer.setProfile', { viewerId, profile: 'panel' })
  await f.watch(viewerId, 500)
  const back = f.frames()[count]!
  assert.deepEqual([back.codec, back.key], ['h264', true])
  assert.ok(back.epoch > f.frames()[0]!.epoch)
})
