import { afterEach, assert, test } from 'orca/testing'
import { createFakeDaemon } from '../testing/fake-daemon.ts'
import { encodeViewerRecord } from '../testing/fake-viewer.ts'
import { startWorker, stopRig, until, waitHealth, type Rig } from '../testing/rig.ts'
import { daemonSnapshot, daemonSpace } from '../testing/wire.ts'
import type { Stream, StreamCall } from '../deps.ts'

type FakeCall = { onHead: StreamCall['onHead']; onData: StreamCall['onData']; onEnd: StreamCall['onEnd'] }

function fakeStream() {
  const calls: FakeCall[] = []
  const stream: Stream = (call) => {
    const entry: FakeCall = { ...call }
    calls.push(entry)
    return { abort() { entry.onEnd() } }
  }
  return { calls, stream }
}

const flushIO = async (turns = 8): Promise<void> => {
  for (let i = 0; i < turns; i++) await new Promise<void>((resolve) => setImmediate(resolve))
}
const join = (parts: Uint8Array[]): Uint8Array => {
  const out = new Uint8Array(parts.reduce((sum, part) => sum + part.length, 0))
  let at = 0
  for (const part of parts) {
    out.set(part, at)
    at += part.length
  }
  return out
}
const frameRecord = (payload: Uint8Array, over: Record<string, unknown> = {}): Uint8Array =>
  encodeViewerRecord({
    type: 'frame', epoch: 1, codec: 'h264', key: true,
    width: 960, height: 600, timestampUs: 1, ...over
  }, payload)
const framePosts = (r: Rig) =>
  r.worker.posts.filter((post) => post.event === 'viewer.frame').map((post) => post.payload as {
    seq: number; key: boolean; codec: string; data: string
  })
const keyRequests = (r: Rig) => r.requests().filter((request) => request.path.endsWith('/key'))

let rig: Rig | null = null
afterEach(async () => {
  await stopRig(rig)
  rig = null
})

test('the 151st frame in 10 s is dropped, nothing goes out until a key frame, and seq has no gaps', async () => {
  const daemon = await createFakeDaemon({
    snapshot: daemonSnapshot({ spaces: [daemonSpace('app')] })
  })
  daemon.override = (request) => (request.path.endsWith('/key') ? { json: {} } : undefined)
  const fake = fakeStream()
  rig = await startWorker({ daemon, stream: fake.stream })
  const r = rig
  await waitHealth(r)
  const pending = r.worker.request(
    'viewer.open',
    { spaceId: 'app', profile: 'tab', codecs: ['h264', 'jpeg'], takeOver: true },
    { panel: 'tab' }
  )
  await until(() => fake.calls.length, (count) => count >= 1)
  const call = fake.calls[0]!
  call.onHead(200)
  call.onData(encodeViewerRecord({ type: 'opened', viewerId: 'v1' }))
  assert.ok((await pending).ok)

  const burst = Array.from({ length: 150 }, (_, i) => frameRecord(new Uint8Array([i % 256])))
  call.onData(join(burst))
  await r.clock.advance(0)
  assert.equal(framePosts(r).length, 150)
  assert.deepEqual(framePosts(r).map((frame) => frame.seq), Array.from({ length: 150 }, (_, i) => i + 1))

  call.onData(frameRecord(new Uint8Array([9]), { key: false }))
  await r.clock.advance(0)
  assert.equal(framePosts(r).length, 150, 'the 151st frame is dropped')
  await until(() => keyRequests(r).length, (count) => count >= 1)
  await flushIO()

  call.onData(frameRecord(new Uint8Array([10]), { key: false }))
  await r.clock.advance(0)
  assert.equal(framePosts(r).length, 150, 'deltas stay dropped until a key frame')

  await r.clock.advance(6_000)
  await r.worker.request('viewer.heartbeat', { viewerId: 'v1', lastSeq: 150, needKey: false })
  await r.clock.advance(4_000)
  call.onData(frameRecord(new Uint8Array([11]), { key: false }))
  await r.clock.advance(0)
  assert.equal(framePosts(r).length, 150, 'still waiting for the key frame after the window')
  call.onData(frameRecord(new Uint8Array([12]), { key: true }))
  await r.clock.advance(0)
  const recovered = framePosts(r)
  assert.equal(recovered.length, 151)
  assert.deepEqual([recovered[150]!.seq, recovered[150]!.key], [151, true])

  const big = new Uint8Array(184_320)
  big.fill(7)
  call.onData(frameRecord(big, { width: 1600, height: 1000, timestampUs: 9_000_000 }))
  await r.clock.advance(0)
  const last = framePosts(r).at(-1)!
  assert.equal(last.data.length, 245_760)
  assert.ok(JSON.stringify(last).length < 256 * 1024, 'whole post stays under 256 KiB')
})

test('while dropping, frames keep asking for a key no more than once a second', async () => {
  const daemon = await createFakeDaemon({
    snapshot: daemonSnapshot({ spaces: [daemonSpace('app')] })
  })
  daemon.override = (request) => (request.path.endsWith('/key') ? { json: {} } : undefined)
  const fake = fakeStream()
  rig = await startWorker({ daemon, stream: fake.stream })
  const r = rig
  await waitHealth(r)
  const pending = r.worker.request(
    'viewer.open',
    { spaceId: 'app', profile: 'tab', codecs: ['h264', 'jpeg'], takeOver: true },
    { panel: 'tab' }
  )
  await until(() => fake.calls.length, (count) => count >= 1)
  const call = fake.calls[0]!
  call.onHead(200)
  call.onData(encodeViewerRecord({ type: 'opened', viewerId: 'v1' }))
  assert.ok((await pending).ok)

  const burst = Array.from({ length: 150 }, (_, i) => frameRecord(new Uint8Array([i % 256])))
  call.onData(join(burst))
  await r.clock.advance(0)
  assert.equal(framePosts(r).length, 150)

  const sendDelta = async (): Promise<void> => {
    call.onData(frameRecord(new Uint8Array([1]), { key: false }))
    await r.clock.advance(0)
  }
  await sendDelta()
  assert.equal(framePosts(r).length, 150, 'the dropped frame does not go out')
  await until(() => keyRequests(r).length, (count) => count >= 1)
  await flushIO()
  assert.equal(keyRequests(r).length, 1)

  // Less than a second after the first request: still dropping, frames keep coming.
  await r.clock.advance(500)
  await sendDelta()
  await r.clock.advance(400)
  await sendDelta()
  assert.equal(keyRequests(r).length, 1, 'not before a full second')

  await r.clock.advance(100)
  await sendDelta()
  await until(() => keyRequests(r).length, (count) => count >= 2)
  await flushIO()
  assert.equal(keyRequests(r).length, 2, 'a second request once the second has passed')

  for (let i = 0; i < 5; i++) {
    await r.clock.advance(100)
    await sendDelta()
  }
  await flushIO()
  assert.equal(keyRequests(r).length, 2, 'no more than one key request a second')
})
