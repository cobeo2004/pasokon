import { afterEach, assert, mountWorker, test, type TestWorker } from 'orca/testing'
import type { PluginRequests } from 'orca'
import type { Frame, Snapshot } from '../src/protocol.ts'
import { codecString } from '../src/ui/core/avc.ts'
import { createFrameGate } from '../src/ui/core/frame-gate.ts'
import { fakeClock } from '../src/ui/testing/fake-clock.ts'
import activate, { deactivate } from './worker.ts'

let worker: TestWorker | undefined
afterEach(() => worker?.deactivate())

async function start() {
  const clock = fakeClock(1_000_000)
  worker = await mountWorker({ default: (orca) => activate(orca, clock), deactivate })
  const w = worker
  const frames = () => w.posts.filter((p) => p.event === 'viewer.frame').map((p) => p.payload as Frame)
  const ended = () => w.posts.filter((p) => p.event === 'viewer.ended').map((p) => p.payload as { viewerId: string; why: string })
  const state = () => w.request('state.get')
  async function open(codecs: ('h264' | 'jpeg')[] = ['h264', 'jpeg'], profile: 'panel' | 'tab' = 'panel') {
    const answer = await w.request('viewer.open', { spaceId: 'app', profile, codecs })
    assert.ok(answer.ok)
    return answer.value.viewerId
  }
  /** Time passes with a surface heartbeating, as a real one does. */
  async function watch(viewerId: string, ms: number) {
    for (let t = 0; t < ms; t += 1000) {
      await clock.advance(Math.min(1000, ms - t))
      await w.request('viewer.heartbeat', { viewerId, lastSeq: 0, needKey: false })
    }
  }
  return { w, clock, frames, ended, state, open, watch }
}

test('state.get answers the chosen scenario, and a new choice has a higher rev', async () => {
  const f = await start()
  const first = await f.state()
  assert.equal(first.spaces[0]!.lease.owner, 'agent')
  assert.ok((await f.w.request('fixture.set', { name: 'agent-asks' })).ok)
  const second = await f.state()
  assert.equal(second.spaces[0]!.lease.owner, 'agent_requested_human')
  assert.ok(second.rev > first.rev)
  const posted = f.w.posts.filter((p) => p.event === 'state.changed').at(-1)!.payload as Snapshot
  assert.equal(posted.rev, second.rev)
  assert.equal((await f.w.request('fixture.set', { name: 'nope' })).ok, false)
})

test('fixture.calls lists what the UI sent, in order, until cleared', async () => {
  const f = await start()
  await f.state()
  await f.w.request('lease.take', { spaceId: 'app' })
  assert.deepEqual(await f.w.request('fixture.calls'), [
    { name: 'state.get', input: null },
    { name: 'lease.take', input: { spaceId: 'app' } }
  ])
  await f.w.request('fixture.clear')
  assert.deepEqual(await f.w.request('fixture.calls'), [])
})

const bytesOf = (data: string) => Uint8Array.from(atob(data), (c) => c.charCodeAt(0))

test('the tab profile gets the generated clip at 12 frames a second, sent to the asking surface only', async () => {
  const f = await start()
  const viewerId = await f.open(['h264', 'jpeg'], 'tab')
  await f.watch(viewerId, 5000)
  const frames = f.frames()
  assert.ok(frames.length >= 59 && frames.length <= 61, `${frames.length} frames in 5 s`)
  assert.deepEqual(frames.map((x) => x.seq), frames.map((_, i) => i + 1))
  // The test host gives every caller the id `test-panel`; a broadcast would have none.
  assert.ok(f.w.posts.filter((p) => p.event === 'viewer.frame').every((p) => p.panel === 'test-panel'))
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

test('opening another viewer displaces the first', async () => {
  const f = await start()
  const first = await f.open()
  const second = await f.open()
  assert.notEqual(first, second)
  assert.deepEqual(f.ended().map((e) => [e.viewerId, e.why]), [[first, 'displaced']])
  assert.equal(f.w.posts.find((p) => p.event === 'viewer.ended')!.panel, 'test-panel')
})

test('a viewer nobody has heard from for 7 s times out', async () => {
  const f = await start()
  await f.open()
  await f.clock.advance(7500)
  assert.deepEqual(f.ended().map((e) => e.why), ['timed_out'])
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

test('the lease moves with take and hand back, and input needs its epoch', async () => {
  const f = await start()
  const viewerId = await f.open()
  const input = (epoch: number) => f.w.request('viewer.input', { viewerId, epoch, events: [] })
  const early = await input(1)
  assert.equal(!early.ok && early.error.code, 'stale_lease', 'not while an agent has it')
  const taken = await f.w.request('lease.take', { spaceId: 'app' })
  assert.ok(taken.ok && taken.value.lease.owner === 'human')
  const epoch = taken.value.lease.epoch
  assert.equal((await input(epoch)).ok, true)
  assert.equal((await input(epoch - 1)).ok, false)
  const stale = await f.w.request('lease.handBack', { spaceId: 'app', epoch: epoch - 1, note: '' })
  assert.equal(!stale.ok && stale.error.code, 'stale_lease')
  const back = await f.w.request('lease.handBack', { spaceId: 'app', epoch, note: 'done' })
  assert.ok(back.ok && back.value.lease.owner === 'agent' && back.value.lease.epoch === epoch + 1)
})

test('fixture.act makes input answer rate_limited or stale_lease', async () => {
  const f = await start()
  const viewerId = await f.open()
  const taken = await f.w.request('lease.take', { spaceId: 'app' })
  assert.ok(taken.ok)
  const input = () => f.w.request('viewer.input', { viewerId, epoch: taken.value.lease.epoch, events: [] })
  await f.w.request('fixture.act', { do: 'rate_limited' })
  await assert.rejects(input(), (error) => (error as { code?: string }).code === 'rate_limited')
  assert.equal((await input()).ok, true)
  await f.w.request('fixture.act', { do: 'stale_lease' })
  const stale = await input()
  assert.equal(!stale.ok && stale.error.code, 'stale_lease')
  assert.equal((await input()).ok, true)
})

test('start and create stop at the limit', async () => {
  const f = await start()
  await f.w.request('fixture.set', { name: 'limit-reached' })
  const started = await f.w.request('space.run', { spaceId: 'app', op: 'start' })
  assert.equal(!started.ok && started.error.code, 'space_limit_reached')
  const made = await f.w.request('space.create', { name: 'New one', workspaceId: null, source: { kind: 'docker' } })
  assert.equal(!made.ok && made.error.code, 'space_limit_reached')
  assert.ok((await f.w.request('space.run', { spaceId: 'docs', op: 'stop' })).ok)
  assert.ok((await f.w.request('space.run', { spaceId: 'app', op: 'start' })).ok)
})

// A Record, so a request added to the contract fails tsc here until the fixture answers it.
const EVERY: { [K in Exclude<keyof PluginRequests, `fixture.${string}`>]: PluginRequests[K] extends { input: infer I } ? I : null } = {
  'state.get': null,
  'setup.recheck': null,
  'setup.run': { check: 'image' },
  'setup.copyCommand': { check: 'sidecar' },
  'space.create': { name: 'n', workspaceId: null, source: { kind: 'remote', url: 'u', token: 'SECRET-TOKEN' } },
  'space.run': { spaceId: 'app', op: 'keep' },
  'space.logs': { spaceId: 'app' },
  'orphan.run': { runtimeId: 'r1', op: 'stop' },
  'lease.take': { spaceId: 'app' },
  'lease.handBack': { spaceId: 'app', epoch: 1, note: 'SECRET-NOTE' },
  'viewer.open': { spaceId: 'app', profile: 'tab', codecs: ['h264'] },
  'viewer.setProfile': { viewerId: 'x', profile: 'tab' },
  'viewer.heartbeat': { viewerId: null, lastSeq: 0, needKey: false },
  'viewer.close': { viewerId: 'x' },
  'viewer.input': { viewerId: 'x', epoch: 1, events: [{ kind: 'key', key: 'SECRET-KEY', code: 'KeyS', down: true, repeat: false, mods: [] }] },
  'tab.open': { spaceId: 'app' },
  'external.prepare': { spaceId: 'app' },
  'clipboard.send': { spaceId: 'app' },
  'clipboard.fetch': { spaceId: 'app' },
  'teleport.apps': { spaceId: 'app' },
  'teleport.plan': { spaceId: 'app', appId: 'a' },
  'teleport.run': { spaceId: 'app', planId: 'p', include: [] }
}

test('every request in the contract is answered, and nothing sent is logged', async () => {
  const f = await start()
  for (const [name, input] of Object.entries(EVERY)) await f.w.request(name as 'state.get', (input ?? undefined) as never)
  assert.ok(f.w.logs.every((line) => !line.includes('SECRET')), f.w.logs.join('\n'))
  assert.deepEqual(f.w.refusals, [])
})
