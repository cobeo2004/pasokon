// While the picture is live in another view, the client asks for it again by itself, quietly.

import { assert, test } from 'orca/testing'
import type { ErrorCode, Result, SpaceStatus } from '../../../protocol.ts'
import { settle } from '../../testing/fake-clock.ts'
import { snapshot, space } from '../../testing/snapshots.ts'
import { deferred, rig, shown, tookOver } from '../../testing/viewer-rig.ts'
import { done, fail } from '../result.ts'

const AWAY = { kind: 'ended', spaceId: 'app', why: 'displaced', message: 'ended: displaced' }
const elsewhere = () => fail<{ viewerId: string }>('viewer_elsewhere', 'Showing elsewhere.')

/** A client whose live picture went to another view, with its computer up all along. */
async function displaced() {
  const r = rig()
  await r.see(shown(1))
  await r.open()
  await r.picture(1)
  const open = r.answers['viewer.open']!
  await r.ended('displaced')
  r.answers['viewer.open'] = elsewhere
  return { ...r, comesBack: () => void (r.answers['viewer.open'] = open) }
}

test('refused ten times, it asks every 5 s, shows nothing new and takes nothing over', async () => {
  const r = await displaced()
  const told = r.states.length
  await r.clock.advance(4999)
  assert.equal(r.opens(), 1)
  await r.clock.advance(1)
  assert.equal(r.opens(), 2)
  await r.clock.advance(45_000)
  assert.deepEqual(tookOver(r), [true, ...Array(10).fill(false)])
  assert.equal(r.states.length, told, 'onState is not called')
  assert.deepEqual(r.state(), AWAY)
  assert.deepEqual(r.sent('viewer.close'), [])
})

test('once the other view is gone, the next try connects, and it is like any other viewer', async () => {
  const r = await displaced()
  await r.clock.advance(7000)
  r.comesBack()
  await r.clock.advance(3000)
  assert.deepEqual(r.state(), { kind: 'connecting', spaceId: 'app', stalled: false })
  assert.equal(r.client.viewerId, 'v2')
  await r.picture(1)
  assert.equal(r.state().kind, 'live')
  await r.clock.advance(10_000) // silent: the first failure reopens
  assert.equal(r.client.viewerId, 'v3')
})

test('a try that is rate limited or fails shows nothing and counts nothing, and the next is 5 s later', async () => {
  const r = await displaced()
  const rejected = (code: string) => () => Promise.reject(Object.assign(new Error(code), { code, retryAfterMs: 8000 }))
  const refused = (code: ErrorCode) => () => fail<{ viewerId: string }>(code, 'No.')
  const answers = [rejected('rate_limited'), rejected('action_failed'), refused('backend_failed'), refused('not_ready')]
  answers.push(refused('space_not_found'), refused('space_not_running'), refused('viewer_gone'))
  const told = r.states.length
  for (const [at, answer] of answers.entries()) {
    r.answers['viewer.open'] = answer
    await r.clock.advance(5000)
    assert.equal(r.opens(), at + 2)
  }
  assert.equal(r.states.length, told)
  assert.deepEqual(r.state(), AWAY)
})

test('the failures counted before are forgotten when a try connects', async () => {
  const r = rig()
  await r.see(shown(1))
  await r.open()
  await r.ended('stream_failed') // one failure: it reopens
  await r.ended('displaced')
  await r.clock.advance(5000)
  assert.equal(r.state().kind, 'connecting')
  await r.ended('stream_failed')
  assert.equal(r.state().kind, 'connecting', 'again the first in a row')
})

test('a hidden page asks nothing, and asks at once when it shows again', async () => {
  const r = await displaced()
  r.client.setVisible(false)
  await r.clock.advance(60_000)
  assert.equal(r.opens(), 1)
  r.client.setVisible(true)
  await settle()
  assert.equal(r.opens(), 2)
  await r.clock.advance(5000)
  assert.equal(r.opens(), 3)
})

test('a computer that is not running, or pasokon not ready, asks nothing', async () => {
  const r = await displaced()
  await r.see(shown(2, 'stopped'))
  await r.clock.advance(30_000)
  await r.see(shown(3, 'running', 'blocked'))
  await r.clock.advance(30_000)
  r.client.setVisible(false)
  r.client.setVisible(true)
  await settle()
  assert.equal(r.opens(), 1)
  assert.deepEqual(r.state(), AWAY)
})

test('after a restart it waits until the computer has been up 5 s without a break, so the other view is first', async () => {
  const r = await displaced()
  await r.clock.advance(1000)
  await r.see(shown(2, 'running', 'blocked'))
  await r.clock.advance(3000)
  await r.see(shown(3))
  await r.clock.advance(1500) // the first 5 s end here, 1.5 s after it came back
  assert.equal(r.opens(), 1)
  await r.see(shown(4, 'stopped'))
  await r.see(shown(5))
  await r.clock.advance(4999)
  r.client.setVisible(false)
  r.client.setVisible(true)
  await settle()
  assert.equal(r.opens(), 1, 'nor when it becomes visible')
  await r.clock.advance(1)
  r.client.setVisible(false)
  r.client.setVisible(true)
  await settle()
  assert.equal(r.opens(), 2)
})

/** This computer up, and another, which the other view may be on, as `status` says. */
const beside = (rev: number, status: SpaceStatus) => snapshot(rev, { spaces: [space('app'), space('web', { status })] })
const BUSY: SpaceStatus = { kind: 'busy', op: 'restarting' }
const STOPPED: SpaceStatus = { kind: 'stopped' }

test('a busy computer holds the tries back for no longer than a minute', async () => {
  const r = await displaced()
  await r.see(beside(2, BUSY))
  await r.clock.advance(55_000)
  assert.equal(r.opens(), 1)
  await r.clock.advance(10_000) // the minute, and then the 5 s that any change gets
  assert.deepEqual(tookOver(r), [true, false])
})

test('two busy spells with a break between start the minute again', async () => {
  const r = await displaced()
  await r.see(beside(2, BUSY))
  await r.clock.advance(40_000)
  await r.see(beside(3, STOPPED))
  await r.clock.advance(1000)
  await r.see(beside(4, BUSY))
  await r.clock.advance(55_000)
  assert.equal(r.opens(), 1)
  await r.clock.advance(15_000)
  assert.equal(r.opens(), 2)
})

test('a restart of the other view\'s computer within the minute holds the tries until it has been up 5 s', async () => {
  const r = await displaced()
  await r.see(beside(2, { kind: 'running' }))
  await r.clock.advance(1000)
  await r.see(beside(3, BUSY))
  await r.clock.advance(45_000)
  await r.see(beside(4, { kind: 'running' }))
  await r.clock.advance(4999)
  assert.equal(r.opens(), 1)
  await r.clock.advance(5001)
  assert.equal(r.opens(), 2)
})

test('Show here while a quiet try is on its way wins, whichever is answered first', async () => {
  for (const quietFirst of [true, false]) {
    const r = await displaced()
    const quiet = deferred<Result<{ viewerId: string }>>()
    const here = deferred<Result<{ viewerId: string }>>()
    r.answers['viewer.open'] = () => quiet.promise
    await r.clock.advance(5000)
    r.answers['viewer.open'] = () => here.promise
    await r.open('app', true)
    assert.deepEqual(tookOver(r), [true, false, true])
    const answers = [() => quiet.resolve(done({ viewerId: 'quiet' })), () => here.resolve(done({ viewerId: 'here' }))]
    for (const answer of quietFirst ? answers : answers.reverse()) {
      answer()
      await settle()
    }
    assert.equal(r.client.viewerId, 'here')
    assert.deepEqual(r.sent('viewer.close'), [{ viewerId: 'quiet' }])
    assert.equal(r.state().kind, 'connecting')
    await r.picture(1)
    await r.clock.advance(5000)
    assert.equal(r.opens(), 3, 'the asking has stopped')
  }
})

test('dispose while a quiet try is on its way closes what comes, and leaves no timer', async () => {
  const r = await displaced()
  const quiet = deferred<Result<{ viewerId: string }>>()
  r.answers['viewer.open'] = () => quiet.promise
  await r.clock.advance(5000)
  r.client.dispose()
  quiet.resolve(done({ viewerId: 'late' }))
  await settle()
  assert.deepEqual(r.sent('viewer.close'), [{ viewerId: 'late' }])
  assert.deepEqual(r.state(), { kind: 'closed' })
  assert.equal(r.clock.pending(), 0)
})

test('closing, and any other open, end the asking', async () => {
  for (const leave of ['close', 'open'] as const) {
    const r = await displaced()
    r.comesBack()
    if (leave === 'close') r.client.close()
    else await r.open('app', false)
    const opens = r.opens()
    await r.clock.advance(5000)
    assert.equal(r.opens(), opens)
  }
})

test('a viewer a quiet try got that was taken back before the answer is asked for again', async () => {
  const r = await displaced()
  const quiet = deferred<Result<{ viewerId: string }>>()
  r.answers['viewer.open'] = () => quiet.promise
  await r.clock.advance(5000)
  await r.ended('displaced', 'v2')
  r.answers['viewer.open'] = elsewhere
  quiet.resolve(done({ viewerId: 'v2' }))
  await settle()
  assert.deepEqual(r.state(), AWAY)
  await r.clock.advance(5000)
  assert.equal(r.opens(), 3)
})
