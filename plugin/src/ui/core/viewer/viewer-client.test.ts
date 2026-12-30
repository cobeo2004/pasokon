import { assert, test } from 'orca/testing'
import type { FrameCodec, Lease, Result, Snapshot, ViewerEnd } from '../../../protocol.ts'
import { fakeClock, settle } from '../../testing/fake-clock.ts'
import { frame } from '../../testing/frames.ts'
import { agentLease, humanLease, snapshot, space } from '../../testing/snapshots.ts'
import { done, fail } from '../result.ts'
import type { Request } from '../state/store.ts'
import { createViewerClient, type ViewerState } from './viewer-client.ts'

type Beat = { viewerId: string | null; lastSeq: number; needKey: boolean }

/** A client on a fake clock, with a worker that says yes to everything unless a test changes it. */
function rig({
  surface = 'panel' as 'panel' | 'tab',
  codecs = ['h264', 'jpeg'] as FrameCodec[]
} = {}) {
  const clock = fakeClock(1000)
  const calls: { name: string; input: any }[] = []
  const states: ViewerState[] = []
  const drawn: number[] = []
  const revs: [number, number][] = []
  /** When the client said that heartbeats go unanswered. */
  const unanswered: number[] = []
  let opened = 0
  const answers: Record<string, (input: any) => unknown> = {
    'viewer.open': () => done({ viewerId: `v${++opened}` }),
    'viewer.heartbeat': () => ({ rev: 1, viewer: 'live' }),
    'viewer.close': () => done(null),
    'viewer.setProfile': () => done(null)
  }
  const request = (name: string, input: unknown) => {
    calls.push({ name, input })
    return Promise.resolve().then(() => answers[name]!(input))
  }
  const client = createViewerClient({
    request: request as unknown as Request,
    now: clock.now,
    setTimer: clock.setTimer,
    surface,
    codecs: async () => codecs,
    onFrame: (f) => drawn.push(f.seq),
    onState: (s) => states.push(s),
    onRev: (rev, sentAt) => revs.push([rev, sentAt]),
    onUnanswered: () => unanswered.push(clock.now())
  })
  const sent = (name: string) => calls.filter((call) => call.name === name).map((call) => call.input)

  return {
    clock,
    client,
    answers,
    states,
    drawn,
    revs,
    unanswered,
    sent,
    opens: () => sent('viewer.open').length,
    asks: () => (sent('viewer.heartbeat') as Beat[]).filter((beat) => beat.needKey).length,
    state: () => client.state,
    async open(spaceId = 'app', takeOver = true) {
      client.open(spaceId, takeOver)
      await settle()
    },
    /** A frame for whichever viewer is open now. */
    async picture(seq: number, over: Parameters<typeof frame>[1] = {}) {
      client.frame(frame(seq, { viewerId: client.viewerId!, key: true, ...over }))
      await settle()
    },
    async ended(why: ViewerEnd, viewerId = client.viewerId!) {
      client.ended({ viewerId, why, message: `ended: ${why}` })
      await settle()
    },
    async see(next: Snapshot) {
      client.onSnapshot(next)
      await settle()
    },
    /** A still every 2 s for this long, as the idle profile sends. */
    async stills(ms: number) {
      for (let passed = 0, seq = clock.now(); passed < ms; passed += 2000) {
        client.frame(frame(++seq, { viewerId: client.viewerId!, codec: 'jpeg', key: true }))
        await clock.advance(2000)
      }
    }
  }
}

const shown = (rev: number, status: 'running' | 'stopped' = 'running', health: 'ok' | 'blocked' = 'ok', lease?: Lease) =>
  snapshot(rev, {
    health: { state: health, checks: [] },
    spaces: [space('app', { status: { kind: status }, lease: lease ?? agentLease() })]
  })

/** A promise a test settles when it likes. */
function deferred<T>() {
  let resolve!: (value: T) => void
  const promise = new Promise<T>((r) => (resolve = r))
  return { promise, resolve }
}

test('opens with its profile and codecs, and is live from the first picture', async () => {
  const r = rig()
  await r.open()
  assert.deepEqual(r.sent('viewer.open'), [{ spaceId: 'app', profile: 'panel', codecs: ['h264', 'jpeg'], takeOver: true }])
  assert.deepEqual(r.state(), { kind: 'connecting', spaceId: 'app', stalled: false })
  assert.equal(r.client.viewerId, 'v1')
  await r.picture(1)
  assert.deepEqual(r.state(), { kind: 'live', spaceId: 'app' })
  assert.deepEqual(r.drawn, [1])
})

test('the tab asks for the tab profile', async () => {
  const r = rig({ surface: 'tab', codecs: ['jpeg'] })
  await r.open()
  assert.deepEqual(r.sent('viewer.open'), [{ spaceId: 'app', profile: 'tab', codecs: ['jpeg'], takeOver: true }])
})

test('heartbeats every 2 s, with or without a viewer, and reports the rev with its send time', async () => {
  const r = rig()
  await r.clock.advance(4000)
  assert.deepEqual(r.sent('viewer.heartbeat'), [
    { viewerId: null, lastSeq: 0, needKey: false },
    { viewerId: null, lastSeq: 0, needKey: false }
  ])
  assert.deepEqual(r.revs, [[1, 3000], [1, 5000]])
  await r.open()
  await r.picture(7)
  await r.clock.advance(2000)
  assert.deepEqual(r.sent('viewer.heartbeat').at(-1), { viewerId: 'v1', lastSeq: 7, needKey: false })
})

/** Heartbeats answered in turn: 'ok', or the code each fails with. The last one repeats. */
function heartbeats(r: ReturnType<typeof rig>, ...turns: string[]) {
  let turn = 0
  r.answers['viewer.heartbeat'] = () => {
    const code = turns[Math.min(turn++, turns.length - 1)]!
    if (code !== 'ok') throw Object.assign(new Error(code), { code })
    return { rev: 1, viewer: 'live' }
  }
}

test('two heartbeats in a row that fail or time out say nobody is answering, viewer or not', async () => {
  for (const code of ['action_failed', 'timeout']) {
    const r = rig()
    heartbeats(r, code)
    await r.clock.advance(3900)
    assert.deepEqual(r.unanswered, [], `one ${code} is not enough`)
    await r.clock.advance(200)
    assert.deepEqual(r.unanswered, [5000], code)
  }
})

test('an answered heartbeat starts the count again', async () => {
  const r = rig()
  heartbeats(r, 'action_failed', 'ok', 'action_failed', 'ok')
  await r.clock.advance(20_000)
  assert.deepEqual(r.unanswered, [])
})

test('a rate limited heartbeat neither counts nor starts the count again', async () => {
  const limited = rig()
  heartbeats(limited, 'rate_limited')
  await limited.clock.advance(20_000)
  assert.deepEqual(limited.unanswered, [], 'rate limits alone')

  const between = rig()
  heartbeats(between, 'action_failed', 'rate_limited', 'action_failed', 'ok')
  await between.clock.advance(6100)
  assert.deepEqual(between.unanswered, [7000])
})

test('a gap, or a lost decoder, asks for a key frame at once and at most once a second', async () => {
  const r = rig()
  await r.open()
  await r.picture(1)
  await r.picture(3, { key: false })
  assert.equal(r.asks(), 1)
  await r.picture(5, { key: false })
  r.client.needKey()
  await settle()
  assert.equal(r.asks(), 1)
  await r.clock.advance(1000)
  r.client.needKey()
  await settle()
  assert.equal(r.asks(), 2)
  assert.deepEqual(r.drawn, [1])
})

test('frames of another viewer are ignored', async () => {
  const r = rig()
  await r.open()
  r.client.frame(frame(1, { viewerId: 'old', key: true }))
  assert.deepEqual(r.drawn, [])
  assert.equal(r.state().kind, 'connecting')
})

test('close closes the viewer, and an open answer that comes late is closed too', async () => {
  const r = rig()
  await r.open()
  r.client.close()
  await settle()
  assert.deepEqual(r.sent('viewer.close'), [{ viewerId: 'v1' }])
  assert.deepEqual(r.state(), { kind: 'closed' })

  const late = deferred<Result<{ viewerId: string }>>()
  r.answers['viewer.open'] = () => late.promise
  await r.open()
  r.client.close()
  late.resolve(done({ viewerId: 'late' }))
  await settle()
  assert.deepEqual(r.sent('viewer.close').at(-1), { viewerId: 'late' })
  assert.equal(r.client.viewerId, null)
  assert.deepEqual(r.state(), { kind: 'closed' })
})

test('opening another Space closes the old viewer first, and a replaced answer is closed', async () => {
  const r = rig()
  await r.open('app')
  await r.open('web')
  assert.deepEqual(r.sent('viewer.close'), [{ viewerId: 'v1' }])
  assert.equal(r.client.viewerId, 'v2')

  const late = deferred<Result<{ viewerId: string }>>()
  r.answers['viewer.open'] = () => late.promise
  await r.open('one')
  r.answers['viewer.open'] = () => done({ viewerId: 'two' })
  await r.open('two')
  late.resolve(done({ viewerId: 'one' }))
  await settle()
  assert.equal(r.client.viewerId, 'two')
  assert.deepEqual(r.sent('viewer.close').at(-1), { viewerId: 'one' })
})

test('a displaced viewer never reopens by itself', async () => {
  const r = rig()
  await r.open()
  await r.picture(1)
  await r.ended('displaced')
  assert.deepEqual(r.state(), { kind: 'ended', spaceId: 'app', why: 'displaced', message: 'ended: displaced' })
  assert.equal(r.client.viewerId, null)
  r.client.setVisible(false)
  await r.clock.advance(60_000)
  r.client.setVisible(true)
  await r.see(shown(5))
  await r.clock.advance(60_000)
  assert.equal(r.opens(), 1)
  assert.deepEqual(r.sent('viewer.close'), [], 'it is gone already')
  await r.open()
  assert.equal(r.opens(), 2, 'Show here')
})

test('a displacement posted before the open answers is still honoured', async () => {
  const r = rig()
  const slow = deferred<Result<{ viewerId: string }>>()
  r.answers['viewer.open'] = () => slow.promise
  await r.open()
  await r.ended('displaced', 'v1')
  slow.resolve(done({ viewerId: 'v1' }))
  await settle()
  assert.equal(r.state().kind, 'ended')
  r.answers['viewer.heartbeat'] = () => ({ rev: 1, viewer: 'gone' })
  await r.clock.advance(60_000)
  assert.equal(r.opens(), 1)
})

test('a viewer that timed out reopens, once visible', async () => {
  const r = rig()
  await r.open()
  await r.picture(1)
  await r.ended('timed_out')
  assert.equal(r.opens(), 2)

  r.client.setVisible(false)
  await r.ended('timed_out')
  await r.clock.advance(60_000)
  assert.equal(r.opens(), 2)
  assert.equal(r.state().kind, 'ended')
  r.client.setVisible(true)
  await settle()
  assert.equal(r.opens(), 3)
})

test('gone after a worker restart reopens once', async () => {
  const r = rig()
  await r.open()
  await r.picture(1)
  r.answers['viewer.heartbeat'] = (beat: Beat) => ({ rev: 1, viewer: beat.viewerId === 'v1' ? 'gone' : 'live' })
  await r.clock.advance(2000)
  assert.equal(r.opens(), 2)
  assert.equal(r.client.viewerId, 'v2')
  await r.picture(1)
  assert.equal(r.state().kind, 'live')
})

test('a second gone within 30 s ends as failed; a later one reopens again', async () => {
  const gone = (beat: Beat) => ({ rev: 1, viewer: beat.viewerId ? 'gone' : 'live' })
  const r = rig()
  await r.open()
  r.answers['viewer.heartbeat'] = gone
  await r.clock.advance(4000)
  assert.equal(r.opens(), 2)
  assert.equal(r.state().kind, 'failed')

  const later = rig()
  await later.open()
  later.answers['viewer.heartbeat'] = gone
  await later.clock.advance(2000)
  later.answers['viewer.heartbeat'] = () => ({ rev: 1, viewer: 'live' })
  await later.stills(32_000)
  later.answers['viewer.heartbeat'] = gone
  await later.clock.advance(2000)
  assert.equal(later.opens(), 3)
  assert.equal(later.state().kind, 'connecting')
})

test('an answer about an older viewer is ignored', async () => {
  const r = rig()
  await r.open()
  const slow = deferred<{ rev: number; viewer: 'gone' }>()
  r.answers['viewer.heartbeat'] = () => slow.promise
  await r.clock.advance(2000)
  await r.open('web')
  slow.resolve({ rev: 1, viewer: 'gone' })
  await settle()
  assert.equal(r.client.viewerId, 'v2')
  assert.equal(r.opens(), 2)
})

test('a still screen for 60 s with key frames answered never fails', async () => {
  const r = rig()
  await r.open()
  await r.picture(1)
  let seq = 1
  r.answers['viewer.heartbeat'] = (beat: Beat) => {
    if (beat.needKey) r.clock.setTimer(() => void r.picture(++seq), 8)
    return { rev: 1, viewer: 'live' }
  }
  await r.clock.advance(60_000)
  assert.equal(r.state().kind, 'live')
  assert.equal(r.opens(), 1)
  assert.equal(r.asks(), 11)
})

test('5 s of silence asks for a key frame, 10 s reopens, and the second failure in a row stays', async () => {
  const r = rig()
  await r.open()
  await r.picture(1)
  await r.clock.advance(4999)
  assert.equal(r.asks(), 0)
  await r.clock.advance(1)
  assert.equal(r.asks(), 1)
  await r.clock.advance(4999)
  assert.equal(r.opens(), 1)
  await r.clock.advance(1)
  assert.equal(r.opens(), 2)
  assert.deepEqual(r.state(), { kind: 'connecting', spaceId: 'app', stalled: true })
  assert.deepEqual(r.sent('viewer.close'), [{ viewerId: 'v1' }])
  await r.clock.advance(10_000)
  assert.deepEqual(r.state(), { kind: 'failed', spaceId: 'app', message: null })
  assert.deepEqual(r.sent('viewer.close'), [{ viewerId: 'v1' }, { viewerId: 'v2' }])
  await r.clock.advance(60_000)
  assert.equal(r.opens(), 2)
  await r.open()
  assert.equal(r.opens(), 3, 'Try again')
  await r.clock.advance(10_000)
  assert.equal(r.opens(), 4, 'and the count starts afresh')
})

test('a picture that has lasted 10 s resets the count of failures', async () => {
  const r = rig()
  await r.open()
  await r.clock.advance(10_000) // one failure
  await r.picture(1)
  await r.clock.advance(5000)
  await r.picture(2)
  await r.clock.advance(5000)
  await r.picture(3)
  await r.ended('stream_failed')
  assert.equal(r.opens(), 3)
  assert.equal(r.state().kind, 'connecting')
})

test('a stream that fails as soon as it shows a picture stops after 2 opens', async () => {
  const r = rig()
  await r.open()
  for (let i = 0; i < 20 && r.client.viewerId; i++) {
    await r.picture(1)
    await r.ended('stream_failed')
    await r.clock.advance(50)
  }
  assert.equal(r.opens(), 2)
  assert.equal(r.state().kind, 'failed')
})

test('one picture and then silence is not a picture that lasted', async () => {
  const r = rig()
  await r.open()
  await r.picture(1)
  await r.clock.advance(10_000)
  await r.picture(1)
  await r.clock.advance(10_000)
  assert.equal(r.opens(), 2)
  assert.equal(r.state().kind, 'failed')
})

test('frames that draw nothing do not restart the silence clock: one reopen, then failed', async () => {
  const r = rig()
  await r.open()
  for (let seq = 1; seq < 750; seq++) {
    if (r.client.viewerId) await r.picture(seq, { key: false })
    await r.clock.advance(80) // 60 s of delta frames with no key frame before them
  }
  assert.deepEqual(r.drawn, [])
  assert.equal(r.opens(), 2)
  assert.equal(r.state().kind, 'failed')
})

test('a JPEG viewer waits 10 s and asks for nothing', async () => {
  const r = rig({ codecs: ['jpeg'] })
  await r.open()
  await r.picture(1, { codec: 'jpeg' })
  await r.clock.advance(9999)
  assert.equal(r.asks(), 0)
  assert.equal(r.opens(), 1)
  await r.clock.advance(1)
  assert.equal(r.opens(), 2)
  assert.equal(r.asks(), 0)
})

test('a refused open and a failed stream count as failures', async () => {
  const refused = rig()
  refused.answers['viewer.open'] = () => fail('backend_failed', 'The stream did not start.')
  await refused.open()
  assert.equal(refused.opens(), 2)
  assert.deepEqual(refused.state(), { kind: 'failed', spaceId: 'app', message: 'The stream did not start.' })

  const thrown = rig()
  thrown.answers['viewer.open'] = () => Promise.reject(new Error('boom'))
  await thrown.open()
  assert.equal(thrown.opens(), 2)
  assert.equal(thrown.state().kind, 'failed')

  const broken = rig()
  await broken.open()
  await broken.ended('stream_failed')
  assert.equal(broken.opens(), 2)
  await broken.ended('stream_failed')
  assert.deepEqual(broken.state(), { kind: 'failed', spaceId: 'app', message: 'ended: stream_failed' })
  assert.equal(broken.opens(), 2)
})

test('a rate limited open is retried after the wait and is not a failure', async () => {
  const r = rig()
  let refusals = 3
  const open = r.answers['viewer.open']!
  r.answers['viewer.open'] = (input) =>
    refusals-- > 0 ? Promise.reject(Object.assign(new Error('slow down'), { code: 'rate_limited', retryAfterMs: 3000 })) : open(input)
  await r.open()
  await r.clock.advance(2999)
  assert.equal(r.opens(), 1)
  await r.clock.advance(6001)
  assert.equal(r.opens(), 4)
  assert.equal(r.state().kind, 'connecting')
  assert.equal(r.client.viewerId, 'v1')
})

test('the silence clock does not run while hidden', async () => {
  const r = rig()
  await r.open()
  await r.picture(1)
  r.client.setVisible(false)
  await r.clock.advance(60_000)
  assert.equal(r.opens(), 1)
  assert.equal(r.asks(), 0)
  r.client.setVisible(true)
  await r.clock.advance(9999)
  assert.equal(r.opens(), 1)
  await r.clock.advance(1)
  assert.equal(r.opens(), 2)
})

test('hidden for 2 s uses the idle profile, and visible restores it', async () => {
  const r = rig({ surface: 'tab' })
  await r.open()
  await r.picture(1)
  r.client.setVisible(false)
  await r.clock.advance(1999)
  r.client.setVisible(true)
  await r.clock.advance(5000)
  assert.deepEqual(r.sent('viewer.setProfile'), [], 'a short look away changes nothing')
  r.client.setVisible(false)
  await r.clock.advance(1999)
  assert.deepEqual(r.sent('viewer.setProfile'), [])
  await r.clock.advance(1)
  assert.deepEqual(r.sent('viewer.setProfile'), [{ viewerId: 'v1', profile: 'idle' }])
  r.client.setVisible(true)
  await settle()
  assert.deepEqual(r.sent('viewer.setProfile').at(-1), { viewerId: 'v1', profile: 'tab' })
})

test('a viewer opened while long hidden starts idle', async () => {
  const r = rig()
  r.client.setVisible(false)
  await r.clock.advance(2000)
  await r.open()
  assert.equal(r.sent('viewer.open')[0].profile, 'idle')
})

test('a panel left alone for 5 minutes goes idle until it is used', async () => {
  const r = rig()
  await r.open()
  await r.stills(298_000)
  assert.deepEqual(r.sent('viewer.setProfile'), [])
  await r.stills(4000)
  assert.deepEqual(r.sent('viewer.setProfile'), [{ viewerId: 'v1', profile: 'idle' }])
  r.client.activity()
  await settle()
  assert.deepEqual(r.sent('viewer.setProfile').at(-1), { viewerId: 'v1', profile: 'panel' })
})

test('a lease change wakes an idle panel', async () => {
  const r = rig()
  await r.see(shown(1))
  await r.open()
  await r.stills(302_000)
  await r.see(shown(2))
  assert.equal(r.sent('viewer.setProfile').length, 1, 'the same lease is no change')
  await r.see(shown(3, 'running', 'ok', agentLease(2)))
  assert.deepEqual(r.sent('viewer.setProfile').at(-1), { viewerId: 'v1', profile: 'panel' })
})

test('a panel never goes idle while the person controls the Space, and the tab never', async () => {
  const panel = rig()
  await panel.see(shown(1, 'running', 'ok', humanLease()))
  await panel.open()
  await panel.stills(600_000)
  assert.deepEqual(panel.sent('viewer.setProfile'), [])

  const tab = rig({ surface: 'tab' })
  await tab.open()
  await tab.stills(600_000)
  assert.deepEqual(tab.sent('viewer.setProfile'), [])
})

test('a refused profile change is sent again with the next heartbeat', async () => {
  const r = rig()
  await r.open()
  await r.picture(1)
  r.answers['viewer.setProfile'] = () => Promise.reject(new Error('no'))
  r.client.setVisible(false)
  await r.clock.advance(2000)
  const tries = r.sent('viewer.setProfile').length
  r.answers['viewer.setProfile'] = () => done(null)
  await r.clock.advance(4000)
  assert.equal(r.sent('viewer.setProfile').length, tries + 1)
})

test('a refused profile change waits 2 s before it is asked again, however often the pointer moves', async () => {
  for (const refusal of [() => fail('backend_failed', 'no'), () => Promise.reject(new Error('no'))]) {
    const r = rig()
    await r.open()
    await r.stills(302_000)
    const before = r.sent('viewer.setProfile').length
    r.answers['viewer.setProfile'] = refusal
    for (let i = 0; i < 120; i++) {
      r.client.activity() // 1.9 s of pointer movement
      await r.clock.advance(16)
    }
    assert.equal(r.sent('viewer.setProfile').length, before + 1)
    await r.clock.advance(100)
    r.client.activity()
    await settle()
    assert.equal(r.sent('viewer.setProfile').length, before + 2)
  }
})

test('an accepted profile change restarts the silence clock', async () => {
  const r = rig()
  await r.open()
  await r.stills(302_000) // idle now, and the last still was 2 s ago
  await r.clock.advance(7000)
  r.client.activity()
  await settle()
  await r.clock.advance(4999)
  assert.equal(r.asks(), 0)
  assert.equal(r.opens(), 1)
  await r.clock.advance(1)
  assert.equal(r.asks(), 1)
  await r.clock.advance(5000)
  assert.equal(r.opens(), 2)
})

test('refused profile changes never restart the silence clock, so a dead picture is still found', async () => {
  const r = rig()
  await r.open()
  r.answers['viewer.setProfile'] = () => fail('backend_failed', 'no')
  await r.stills(304_000) // left alone: asks for idle, and is refused, every 2 s
  assert.equal(r.opens(), 1)
  await r.clock.advance(10_000)
  assert.equal(r.opens(), 2)
})

test('a Space that stops and starts again reopens once', async () => {
  const r = rig()
  await r.see(shown(1))
  await r.open()
  await r.picture(1)
  await r.ended('space_stopped')
  assert.deepEqual(r.state(), { kind: 'ended', spaceId: 'app', why: 'space_stopped', message: 'ended: space_stopped' })
  await r.see(shown(1))
  assert.equal(r.opens(), 1, 'the Snapshot held when it ended is not news')
  await r.see(shown(2, 'stopped'))
  assert.equal(r.opens(), 1)
  await r.see(shown(3))
  assert.equal(r.opens(), 2)
  await r.see(shown(4))
  assert.equal(r.opens(), 2)
})

test('after the sidecar is lost it reopens once health is ok, whatever the rev', async () => {
  const r = rig()
  await r.see(shown(9000))
  await r.open()
  await r.ended('sidecar_lost')
  await r.see(shown(9001, 'running', 'blocked'))
  assert.equal(r.opens(), 1)
  await r.see(shown(5)) // the worker's clock was set back
  assert.equal(r.opens(), 2)
})

test('close forgets a reopen that was waiting', async () => {
  const r = rig()
  await r.see(shown(1))
  await r.open()
  r.client.setVisible(false)
  await r.ended('timed_out')
  r.client.close()
  r.client.setVisible(true)
  await settle()
  await r.open('app')
  await r.ended('space_stopped')
  r.client.close()
  await r.see(shown(2))
  assert.equal(r.opens(), 2)
})

for (const code of ['space_not_running', 'space_busy', 'not_ready'] as const) {
  test(`an open answered ${code} waits for a newer Snapshot with the Space running and health ok`, async () => {
    const r = rig()
    await r.see(shown(1))
    r.answers['viewer.open'] = () => fail(code, 'Not yet.')
    await r.open()
    assert.equal(r.opens(), 1)
    assert.deepEqual(r.state(), { kind: 'failed', spaceId: 'app', message: 'Not yet.' })
    await r.see(shown(1))
    await r.clock.advance(60_000)
    await r.see(shown(2, 'stopped'))
    await r.see(shown(3, 'running', 'blocked'))
    assert.equal(r.opens(), 1)
    r.answers['viewer.open'] = () => done({ viewerId: 'v2' })
    await r.see(shown(4))
    assert.equal(r.opens(), 2)
    assert.equal(r.client.viewerId, 'v2')
  })
}

test('a running Snapshot that lands while the open is in flight causes the reopen', async () => {
  const r = rig()
  await r.see(shown(1))
  const slow = deferred<Result<{ viewerId: string }>>()
  r.answers['viewer.open'] = () => slow.promise
  await r.open()
  await r.see(shown(2))
  r.answers['viewer.open'] = () => done({ viewerId: 'v2' })
  slow.resolve(fail('space_not_running', 'Not yet.'))
  await settle()
  assert.equal(r.opens(), 2)
  assert.equal(r.client.viewerId, 'v2')
})

test('a fast rising rev reopens a refused viewer at most once every 2 s', async () => {
  const r = rig()
  await r.see(shown(1))
  r.answers['viewer.open'] = () => fail('not_ready', 'Not yet.')
  await r.open()
  for (let rev = 2; rev <= 100; rev++) {
    await r.see(shown(rev))
    await r.clock.advance(100) // 9.9 s in all
  }
  assert.equal(r.opens(), 1 + 5, 'the first, then at 0, 2, 4, 6 and 8 s')
  await r.clock.advance(100)
  assert.equal(r.opens(), 7, 'the last newer Snapshot is not forgotten')
  await r.clock.advance(60_000)
  assert.equal(r.opens(), 7, 'and nothing newer came, so nothing more')
})

type Rig = ReturnType<typeof rig>
const tookOver = (r: Rig) => r.sent('viewer.open').map((input) => input.takeOver)

const reopens: [string, (r: Rig) => Promise<void>][] = [
  ['silence', (r) => r.clock.advance(10_000)],
  ['a failed stream', (r) => r.ended('stream_failed')],
  ['a time out', (r) => r.ended('timed_out')],
  [
    'a time out while hidden, once visible',
    async (r) => {
      r.client.setVisible(false)
      await r.ended('timed_out')
      r.client.setVisible(true)
      await settle()
    }
  ],
  [
    'a viewer the worker no longer knows',
    async (r) => {
      r.answers['viewer.heartbeat'] = () => ({ rev: 1, viewer: 'gone' })
      await r.clock.advance(2000)
    }
  ],
  [
    'the Space stopping and starting',
    async (r) => {
      await r.ended('space_stopped')
      await r.see(shown(2))
    }
  ],
  [
    'the sidecar coming back',
    async (r) => {
      await r.ended('sidecar_lost')
      await r.see(shown(2))
    }
  ]
]

for (const [name, happen] of reopens) {
  test(`a reopen after ${name} does not take over`, async () => {
    const r = rig()
    await r.see(shown(1))
    await r.open()
    await happen(r)
    assert.deepEqual(tookOver(r), [true, false])
  })
}

test('a reopen after a not-running answer does not take over', async () => {
  const r = rig()
  await r.see(shown(1))
  r.answers['viewer.open'] = () => fail('space_not_running', 'Not yet.')
  await r.open()
  r.answers['viewer.open'] = () => done({ viewerId: 'v2' })
  await r.see(shown(2))
  assert.deepEqual(tookOver(r), [true, false])
})

test('a rate limited retry asks as the open it retries asked', async () => {
  for (const takeOver of [true, false]) {
    const r = rig()
    let refusals = 2
    const open = r.answers['viewer.open']!
    const slow = Object.assign(new Error('slow down'), { code: 'rate_limited', retryAfterMs: 1000 })
    r.answers['viewer.open'] = (input) => (refusals-- > 0 ? Promise.reject(slow) : open(input))
    await r.open('app', takeOver)
    await r.clock.advance(2000)
    assert.deepEqual(tookOver(r), [takeOver, takeOver, takeOver])
  }
})

test('viewer_elsewhere is a displacement: no retry, and not a second failure', async () => {
  const r = rig()
  await r.see(shown(1))
  await r.open()
  r.answers['viewer.open'] = () => fail('viewer_elsewhere', 'Showing elsewhere.')
  await r.clock.advance(10_000) // one failure, then the reopen is refused
  assert.deepEqual(r.state(), { kind: 'ended', spaceId: 'app', why: 'displaced', message: 'Showing elsewhere.' })
  r.client.setVisible(false)
  await r.clock.advance(60_000)
  r.client.setVisible(true)
  await r.see(shown(2))
  await r.clock.advance(60_000)
  assert.equal(r.opens(), 2)
})

test('a second open while the first hangs goes live at once, and a late answer to the first is closed and ignored', async () => {
  for (const late of [done({ viewerId: 'v1' }), fail<{ viewerId: string }>('viewer_gone', 'Replaced.')]) {
    const r = rig()
    const slow = deferred<Result<{ viewerId: string }>>()
    r.answers['viewer.open'] = () => slow.promise
    await r.open('app', false)
    r.answers['viewer.open'] = () => done({ viewerId: 'v2' })
    await r.open('app', false)
    assert.equal(r.opens(), 2)
    await r.picture(1)
    assert.equal(r.state().kind, 'live')
    const changes = r.states.length
    slow.resolve(late)
    await settle()
    assert.deepEqual(r.sent('viewer.close'), late.ok ? [{ viewerId: 'v1' }] : [])
    assert.equal(r.client.viewerId, 'v2')
    assert.equal(r.states.length, changes)
    assert.equal(r.opens(), 2)
  }
})

test('an open a person asked for that fails is retried as asked, so one passing error does not lose it', async () => {
  const passing = [
    () => fail('backend_failed', 'Once.'),
    () => Promise.reject(Object.assign(new Error('broke'), { code: 'action_failed' }))
  ]
  for (const failure of passing) {
    for (const takeOver of [true, false]) {
      const r = rig()
      const open = r.answers['viewer.open']!
      r.answers['viewer.open'] = () => {
        r.answers['viewer.open'] = open
        return failure()
      }
      await r.open('app', takeOver)
      assert.deepEqual(tookOver(r), [takeOver, takeOver])
    }
  }
})

test('what a person asked for lasts 2 s from their press: a retry sent later does not take over', async () => {
  const failed = () => fail('backend_failed', 'no')
  const rejected = (code: string, retryAfterMs?: number) => () =>
    Promise.reject(Object.assign(new Error(code), { code, retryAfterMs }))
  const cases = [
    { what: 'a quick error', after: 0, answer: failed, asked: true },
    { what: 'an error after 8 s', after: 8000, answer: failed, asked: false },
    { what: 'a timeout', after: 10_000, answer: rejected('timeout'), asked: false },
    { what: 'a rate limit of 1 s', after: 0, answer: rejected('rate_limited', 1000), asked: true },
    { what: 'a rate limit of 5 s', after: 0, answer: rejected('rate_limited', 5000), asked: false },
    { what: 'viewer_gone at once', after: 0, answer: () => fail('viewer_gone', 'Replaced.'), asked: false }
  ]
  for (const { what, after, answer, asked } of cases) {
    const r = rig()
    const open = r.answers['viewer.open']!
    r.answers['viewer.open'] = () => {
      r.answers['viewer.open'] = open
      return new Promise((resolve) => r.clock.setTimer(() => resolve(answer()), after))
    }
    await r.open('app', true)
    await r.clock.advance(after + 6000)
    assert.deepEqual(tookOver(r), [true, asked], what)
  }
})

test('a refused profile change goes back to the last profile the worker accepted', async () => {
  const r = rig({ surface: 'tab' })
  await r.open()
  await r.picture(1)
  const waiting: ReturnType<typeof deferred<Result>>[] = []
  r.answers['viewer.setProfile'] = () => {
    waiting.push(deferred<Result>())
    return waiting.at(-1)!.promise
  }
  r.client.setVisible(false)
  await r.clock.advance(2000) // asks for idle
  r.client.setVisible(true) // asks for tab again before that is answered
  await settle()
  for (const answer of waiting) answer.resolve(fail('backend_failed', 'no'))
  await settle()
  await r.clock.advance(6000)
  assert.deepEqual(
    r.sent('viewer.setProfile').map((input) => input.profile),
    ['idle', 'tab'],
    'the worker still has the tab profile, so there is nothing more to ask'
  )
})

test('a slow accepted idle after a refused tab does not leave a visible tab on stills', async () => {
  for (const late of [0, 3000]) {
    const r = rig({ surface: 'tab' })
    await r.open()
    await r.picture(1)
    const idle = deferred<Result>()
    r.answers['viewer.setProfile'] = ({ profile }) => (profile === 'idle' ? idle.promise : fail('backend_failed', 'no'))
    r.client.setVisible(false)
    await r.clock.advance(2000)
    r.client.setVisible(true) // asks for the tab profile again, and is refused
    await r.clock.advance(late)
    r.answers['viewer.setProfile'] = () => done(null)
    idle.resolve(done(null)) // the worker is on idle after all
    await r.clock.advance(4000)
    assert.deepEqual(r.sent('viewer.setProfile').map((input) => input.profile), ['idle', 'tab', 'tab'], `${late} ms later`)
  }
})

test('a lost answer to a profile change does not leave a visible tab on stills', async () => {
  const r = rig({ surface: 'tab' })
  await r.open()
  await r.picture(1)
  let worker = 'tab'
  r.answers['viewer.setProfile'] = ({ profile }) => {
    worker = profile
    // The worker does both, but its answer to the first never gets back.
    if (profile === 'idle') throw Object.assign(new Error('lost'), { code: 'timeout' })
    return done(null)
  }
  r.client.setVisible(false)
  await r.clock.advance(2000) // asks for idle
  r.client.setVisible(true) // shown again before a refused change may be asked again
  await r.clock.advance(4000)
  assert.equal(worker, 'tab')
})

test('profile changes answered out of order do not leave a visible tab on stills', async () => {
  const r = rig({ surface: 'tab' })
  await r.open()
  await r.picture(1)
  const waiting: ReturnType<typeof deferred<Result>>[] = []
  r.answers['viewer.setProfile'] = () => {
    waiting.push(deferred<Result>())
    return waiting.at(-1)!.promise
  }
  for (let turn = 0; turn < 2; turn++) {
    r.client.setVisible(false)
    await r.clock.advance(2000) // asks for idle
    r.client.setVisible(true) // and for tab again
    await settle()
  }
  r.answers['viewer.setProfile'] = () => done(null)
  // The worker takes the first tab, then the second idle, which it is left holding.
  for (const [i, ok] of [[1, true], [3, false], [2, true], [0, false]] as const) {
    waiting[i]!.resolve(ok ? done(null) : fail('backend_failed', 'no'))
    await settle()
  }
  await r.clock.advance(4000)
  assert.deepEqual(r.sent('viewer.setProfile').map((input) => input.profile), ['idle', 'tab', 'idle', 'tab', 'tab'])
})

test('an open answered viewer_gone is retried without taking over: another surface may have it now', async () => {
  const r = rig()
  const open = r.answers['viewer.open']!
  r.answers['viewer.open'] = () => {
    r.answers['viewer.open'] = open
    return fail('viewer_gone', 'Replaced.')
  }
  await r.open('app', true)
  assert.deepEqual(tookOver(r), [true, false])
})

test('dispose closes the viewer and stops the heartbeats', async () => {
  const r = rig()
  await r.open()
  r.client.dispose()
  await r.clock.advance(20_000)
  assert.deepEqual(r.sent('viewer.close'), [{ viewerId: 'v1' }])
  assert.deepEqual(r.sent('viewer.heartbeat'), [])
  assert.equal(r.clock.pending(), 0)
})
