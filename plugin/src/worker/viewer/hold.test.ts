import { assert, test } from 'orca/testing'
import { errorText } from '../../ui/core/result.ts'
import { fakeClock } from '../../ui/testing/fake-clock.ts'
import type { Client } from '../daemon/client.ts'
import { realDeps, type Clock, type Stream } from '../deps.ts'
import type { Posts, ViewerEnded } from '../posts.ts'
import { encode, fakeStream, opened } from '../testing/fake-stream.ts'
import { contractSpace } from '../testing/wire.ts'
import { HOLD_MS } from './hold.ts'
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
  const client = {
    ready: () => connected,
    get: async () => ({ ok: true, body: {} }),
    post: async () => ({ ok: true, body: {} }),
    put: async () => ({ ok: true, body: {} })
  } as unknown as Client
  const slot = createViewerSlot({
    deps: { ...realDeps(), clock, stream },
    client,
    connection: () => (connected ? { run: 1, port: 1, token: 't' } : null),
    spaces: () => [contractSpace('app')],
    posts
  })
  return { slot, ended, setConnected: (value: boolean) => { connected = value } }
}

function openOn(h: ReturnType<typeof makeSlot>, panel: string, takeOver = false) {
  return h.slot.open(
    { spaceId: 'app', profile: 'panel', codecs: ['h264'], takeOver },
    { panel, signal: new AbortController().signal }
  )
}

async function openOk(
  h: ReturnType<typeof makeSlot>,
  fake: ReturnType<typeof fakeStream>,
  panel: string,
  id: string,
  takeOver = false
) {
  const before = fake.calls.length
  const answer = openOn(h, panel, takeOver)
  const call = fake.calls[before]!
  call.onHead(200)
  call.onData(opened(id))
  assert.ok(await answer)
  return call
}

async function fail(h: ReturnType<typeof makeSlot>, clock: ReturnType<typeof fakeClock>, call: ReturnType<typeof fakeStream>['calls'][number], why: string) {
  call.onData(encode({ type: 'ended', why }))
  await clock.advance(0)
}

async function expectElsewhere(
  h: ReturnType<typeof makeSlot>,
  fake: ReturnType<typeof fakeStream>,
  panel: string
) {
  const before = fake.calls.length
  const answer = openOn(h, panel, false)
  assert.equal(fake.calls.length, before, 'a refused open must not start a stream')
  assert.deepEqual(await answer, {
    ok: false,
    error: { code: 'viewer_elsewhere', message: errorText('viewer_elsewhere') }
  })
}

test('a failed viewer holds its panel for 3 s; another panel is refused, then allowed', async () => {
  const clock = fakeClock(1_000)
  const fake = fakeStream()
  const h = makeSlot(clock, fake.stream)
  const call = await openOk(h, fake, 'panel', 'v1')
  await fail(h, clock, call, 'stream_failed')
  assert.equal(h.slot.matches('v1'), false)

  await clock.advance(HOLD_MS - 1)
  await expectElsewhere(h, fake, 'tab')
  assert.equal(fake.calls.length, 1)

  await clock.advance(1)
  await openOk(h, fake, 'tab', 'v2', false)
})

test('the same panel opens within the hold and opening clears it', async () => {
  const clock = fakeClock(1_000)
  const fake = fakeStream()
  const h = makeSlot(clock, fake.stream)
  const call = await openOk(h, fake, 'panel', 'v1')
  await fail(h, clock, call, 'stream_failed')
  await openOk(h, fake, 'panel', 'v2', false)
  h.slot.close('v2')
  await openOk(h, fake, 'tab', 'v3', false)
})

test('takeOver goes through within the hold and clears it', async () => {
  const clock = fakeClock(1_000)
  const fake = fakeStream()
  const h = makeSlot(clock, fake.stream)
  const call = await openOk(h, fake, 'panel', 'v1')
  await fail(h, clock, call, 'stream_failed')
  await openOk(h, fake, 'tab', 'v2', true)
  h.slot.close('v2')
  await openOk(h, fake, 'panel', 'v3', false)
})

test('closing the failed viewer id, or deactivate, ends the hold', async () => {
  const clock = fakeClock(1_000)
  const fake = fakeStream()
  const h = makeSlot(clock, fake.stream)
  const call = await openOk(h, fake, 'panel', 'v1')
  await fail(h, clock, call, 'stream_failed')
  h.slot.close('v1')
  await openOk(h, fake, 'tab', 'v2', false)

  const second = makeSlot(clock, fake.stream)
  const other = await openOk(second, fake, 'panel', 'v3')
  await fail(second, clock, other, 'stream_failed')
  second.slot.deactivate()
  await openOk(second, fake, 'tab', 'v4', false)
})

test('stream_failed, sidecar_lost and space_stopped hold; displaced and timed_out leave none', async () => {
  for (const why of ['stream_failed', 'closing', 'space_stopped'] as const) {
    const clock = fakeClock(1_000)
    const fake = fakeStream()
    const h = makeSlot(clock, fake.stream)
    const call = await openOk(h, fake, 'panel', `v-${why}`)
    await fail(h, clock, call, why)
    await expectElsewhere(h, fake, 'tab')
  }

  const displacedClock = fakeClock(1_000)
  const displacedFake = fakeStream()
  const displaced = makeSlot(displacedClock, displacedFake.stream)
  await openOk(displaced, displacedFake, 'panel', 'v1')
  await openOk(displaced, displacedFake, 'tab', 'v2', true)
  displaced.slot.close('v2')
  await openOk(displaced, displacedFake, 'panel', 'v3', false)

  const timeoutClock = fakeClock(1_000)
  const timeoutFake = fakeStream()
  const timed = makeSlot(timeoutClock, timeoutFake.stream)
  await openOk(timed, timeoutFake, 'panel', 'v1')
  await timeoutClock.advance(7_000)
  await openOk(timed, timeoutFake, 'tab', 'v2', false)

  const closeClock = fakeClock(1_000)
  const closeFake = fakeStream()
  const closed = makeSlot(closeClock, closeFake.stream)
  await openOk(closed, closeFake, 'panel', 'v1')
  closed.slot.close('v1')
  await openOk(closed, closeFake, 'tab', 'v2', false)

  for (const ending of ['end', 'abort'] as const) {
    const clock = fakeClock(1_000)
    const fake = fakeStream()
    const h = makeSlot(clock, fake.stream)
    const controller = new AbortController()
    const pending = h.slot.open(
      { spaceId: 'app', profile: 'panel', codecs: ['h264'], takeOver: true },
      { panel: 'panel', signal: controller.signal }
    )
    const call = fake.calls[0]!
    call.onHead(200)
    if (ending === 'end') call.onEnd()
    else controller.abort()
    const answer = await pending
    assert.equal(answer.ok, false)
    await openOk(h, fake, 'tab', 'v2', false)
  }
})
