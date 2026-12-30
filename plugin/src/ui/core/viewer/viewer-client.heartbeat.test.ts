import { assert, test } from 'orca/testing'
import { rig, type Beat } from '../../testing/viewer-rig.ts'
import { fail } from '../result.ts'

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
