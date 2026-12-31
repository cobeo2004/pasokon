import { afterEach, assert, test } from 'orca/testing'
import type { FakeReply } from '../testing/fake-daemon.ts'
import { createFakeDaemon } from '../testing/fake-daemon.ts'
import { encodeViewerRecord } from '../testing/fake-viewer.ts'
import { startWorker, stopRig, until, waitHealth, type Rig } from '../testing/rig.ts'
import { daemonSnapshot, daemonSpace } from '../testing/wire.ts'
import type { Stream, StreamCall } from '../deps.ts'

type FakeCall = {
  onHead: StreamCall['onHead']
  onData: StreamCall['onData']
  onEnd: StreamCall['onEnd']
  aborted: boolean
}

function fakeStream() {
  const calls: FakeCall[] = []
  const stream: Stream = (call) => {
    const entry: FakeCall = { ...call, aborted: false }
    calls.push(entry)
    return {
      abort() {
        if (entry.aborted) return
        entry.aborted = true
        entry.onEnd()
      }
    }
  }
  return { calls, stream }
}

const flushIO = async (turns = 8): Promise<void> => {
  for (let i = 0; i < turns; i++) await new Promise<void>((resolve) => setImmediate(resolve))
}

function deferred<T>() {
  let resolve!: (value: T) => void
  const promise = new Promise<T>((r) => { resolve = r })
  return { promise, resolve }
}

let rig: Rig | null = null
afterEach(async () => {
  await stopRig(rig)
  rig = null
})

async function start() {
  const daemon = await createFakeDaemon({
    snapshot: daemonSnapshot({ spaces: [daemonSpace('app')] })
  })
  const fake = fakeStream()
  rig = await startWorker({ daemon, stream: fake.stream })
  await waitHealth(rig)
  const pending = rig.worker.request(
    'viewer.open',
    { spaceId: 'app', profile: 'panel', codecs: ['h264', 'jpeg'], takeOver: true },
    { panel: 'panel' }
  )
  await until(() => fake.calls.length, (count) => count >= 1)
  const call = fake.calls[0]!
  call.onHead(200)
  call.onData(encodeViewerRecord({ type: 'opened', viewerId: 'v1' }))
  assert.ok((await pending).ok)
  return { r: rig, daemon, fake }
}

const keyRequests = (r: Rig) => r.requests().filter((request) => request.path.endsWith('/key'))
const ended = (r: Rig) => r.worker.posts.filter((post) => post.event === 'viewer.ended')

test('heartbeat answers the rev and live only for the slot id, and never waits for the key request', async () => {
  const { r, daemon } = await start()
  const snapshot = await r.worker.request('state.get')
  assert.deepEqual(
    await r.worker.request('viewer.heartbeat', { viewerId: null, lastSeq: 0, needKey: false }),
    { rev: snapshot.rev, viewer: 'gone' }
  )
  assert.deepEqual(
    await r.worker.request('viewer.heartbeat', { viewerId: 'other', lastSeq: 0, needKey: false }),
    { rev: snapshot.rev, viewer: 'gone' }
  )
  const pending = deferred<FakeReply>()
  daemon.override = (request) => (request.path.endsWith('/key') ? pending.promise : undefined)
  assert.deepEqual(
    await r.worker.request('viewer.heartbeat', { viewerId: 'v1', lastSeq: 0, needKey: true }),
    { rev: snapshot.rev, viewer: 'live' }
  )
  await until(() => keyRequests(r).length, (count) => count >= 1)
  assert.deepEqual(
    await r.worker.request('viewer.heartbeat', { viewerId: 'v1', lastSeq: 0, needKey: true }),
    { rev: snapshot.rev, viewer: 'live' }
  )
  assert.equal(keyRequests(r).length, 1, 'one key request at a time')
  pending.resolve({ json: {} })
  await flushIO()
})

test('key requests are at most one a second, one at a time, and a failure is ignored', async () => {
  const { r, daemon } = await start()
  daemon.override = (request) => (request.path.endsWith('/key') ? { json: {} } : undefined)
  await r.worker.request('viewer.heartbeat', { viewerId: 'v1', lastSeq: 0, needKey: true })
  await until(() => keyRequests(r).length, (count) => count >= 1)
  await flushIO()
  await r.worker.request('viewer.heartbeat', { viewerId: 'v1', lastSeq: 0, needKey: true })
  assert.equal(keyRequests(r).length, 1)
  await r.clock.advance(999)
  await flushIO()
  await r.worker.request('viewer.heartbeat', { viewerId: 'v1', lastSeq: 0, needKey: true })
  assert.equal(keyRequests(r).length, 1, 'not before a full second')
  await r.clock.advance(1)
  await flushIO()
  await r.worker.request('viewer.heartbeat', { viewerId: 'v1', lastSeq: 0, needKey: true })
  await until(() => keyRequests(r).length, (count) => count >= 2)
  await flushIO()

  const held = deferred<FakeReply>()
  daemon.override = (request) => (request.path.endsWith('/key') ? held.promise : undefined)
  await r.clock.advance(1_000)
  await flushIO()
  await r.worker.request('viewer.heartbeat', { viewerId: 'v1', lastSeq: 0, needKey: true })
  await until(() => keyRequests(r).length, (count) => count >= 3)
  await r.clock.advance(2_000)
  await r.worker.request('viewer.heartbeat', { viewerId: 'v1', lastSeq: 0, needKey: true })
  assert.equal(keyRequests(r).length, 3, 'still one at a time past a second')
  held.resolve({ status: 500, json: { error: { code: 'backend_failed', message: 'No.' } } })
  await flushIO()
  assert.equal(ended(r).length, 0, 'a key request failure is ignored')
  assert.equal(
    (await r.worker.request('viewer.heartbeat', { viewerId: 'v1', lastSeq: 0, needKey: false })).viewer,
    'live'
  )
})
