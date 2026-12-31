import { assert, test } from 'orca/testing'
import type { Client } from '../daemon/client.ts'
import { fakeClock } from '../../ui/testing/fake-clock.ts'
import { errorText } from '../../ui/core/result.ts'
import { realDeps, type Clock, type Stream } from '../deps.ts'
import type { Posts, ViewerEnded } from '../posts.ts'
import { fakeStream, opened, type FakeStreamCall } from '../testing/fake-stream.ts'
import { contractSpace } from '../testing/wire.ts'
import { createViewerSlot } from './slot.ts'

type Post = { event: ViewerEnded; panel: string }

function makeSlot(clock: Clock, stream: Stream) {
  const ended: Post[] = []
  const posts = {
    state() {},
    ended(event: ViewerEnded, panel: string) { ended.push({ event, panel }) },
    frame() { return true },
    agent() { return true },
    mayPostNow() { return true }
  } as unknown as Posts
  let connected = true
  let keyRequests = 0
  const client = {
    ready: () => connected,
    get: async () => ({ ok: true, body: {} }),
    post: async (path: string) => {
      if (path.endsWith('/key')) keyRequests += 1
      return { ok: true, body: {} }
    },
    put: async () => ({ ok: true, body: {} })
  } as unknown as Client
  const slot = createViewerSlot({
    deps: { ...realDeps(), clock, stream },
    client,
    connection: () => (connected ? { run: 1, port: 1, token: 't' } : null),
    spaces: () => [contractSpace('app')],
    posts
  })
  return {
    slot,
    ended,
    setConnected: (value: boolean) => { connected = value },
    keys: () => keyRequests
  }
}

test('a stream closing without ended is sidecar_lost when the client has no connection', async () => {
  const clock = fakeClock(1_000)
  const fake = fakeStream()
  const h = makeSlot(clock, fake.stream)
  const pending = h.slot.open(
    { spaceId: 'app', profile: 'panel', codecs: ['h264'], takeOver: true },
    { panel: 'panel', signal: new AbortController().signal }
  )
  const call = fake.calls[0]!
  call.onHead(200)
  call.onData(opened('v2'))
  assert.ok((await pending).ok)
  h.setConnected(false)
  call.onEnd()
  await clock.advance(0)
  assert.deepEqual(h.ended, [{
    event: { viewerId: 'v2', why: 'sidecar_lost', message: 'pasokon stopped answering.' },
    panel: 'panel'
  }])
  assert.equal(h.slot.matches('v2'), false)
})

test('a viewer silent without its timer running does not hold the slot and is ended timed_out', async () => {
  let now = 1_000
  const clock: Clock = { now: () => now, setTimer: () => () => {} }
  let calls: FakeStreamCall[] = []
  const stream: Stream = (call) => {
    const entry: FakeStreamCall = { ...call, aborted: false }
    calls.push(entry)
    return { abort() { entry.aborted = true; entry.onEnd() } }
  }
  const h = makeSlot(clock, stream)
  const first = h.slot.open(
    { spaceId: 'app', profile: 'panel', codecs: ['h264'], takeOver: true },
    { panel: 'panel', signal: new AbortController().signal }
  )
  calls[0]!.onHead(200)
  calls[0]!.onData(opened('v1'))
  assert.ok((await first).ok)
  now += 6_999
  const refused = await h.slot.open(
    { spaceId: 'app', profile: 'panel', codecs: ['h264'], takeOver: false },
    { panel: 'tab', signal: new AbortController().signal }
  )
  assert.equal(!refused.ok && refused.error.code, 'viewer_elsewhere')
  now += 1
  const second = h.slot.open(
    { spaceId: 'app', profile: 'panel', codecs: ['h264'], takeOver: false },
    { panel: 'tab', signal: new AbortController().signal }
  )
  assert.equal(calls[0]!.aborted, true)
  assert.deepEqual(h.ended, [{
    event: { viewerId: 'v1', why: 'timed_out', message: 'The picture timed out.' },
    panel: 'panel'
  }])
  calls[1]!.onHead(200)
  calls[1]!.onData(opened('v2'))
  assert.ok((await second).ok)
})

test('aborting the request signal frees the slot and aborts the stream; onLost while opening answers not_ready', async () => {
  const clock = fakeClock(1_000)
  const fake = fakeStream()
  const h = makeSlot(clock, fake.stream)
  const controller = new AbortController()
  const pending = h.slot.open(
    { spaceId: 'app', profile: 'panel', codecs: ['h264'], takeOver: true },
    { panel: 'panel', signal: controller.signal }
  )
  fake.calls[0]!.onHead(200)
  controller.abort()
  assert.deepEqual(await pending, {
    ok: false,
    error: { code: 'viewer_gone', message: errorText('viewer_gone') }
  })
  assert.equal(fake.calls[0]!.aborted, true)
  assert.equal(h.slot.matches('v1'), false)

  const lost = h.slot.open(
    { spaceId: 'app', profile: 'panel', codecs: ['h264'], takeOver: true },
    { panel: 'panel', signal: new AbortController().signal }
  )
  await Promise.resolve()
  h.slot.lost()
  assert.deepEqual(await lost, {
    ok: false,
    error: { code: 'not_ready', message: errorText('not_ready') }
  })
  assert.equal(fake.calls[1]!.aborted, true)
})
