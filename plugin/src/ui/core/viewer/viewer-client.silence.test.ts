import { assert, test } from 'orca/testing'
import { settle } from '../../testing/fake-clock.ts'
import { frame } from '../../testing/frames.ts'
import { rig, type Beat } from '../../testing/viewer-rig.ts'
import { fail } from '../result.ts'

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

/** A still that reaches the player, read or not, and painted on no page. */
async function still(r: ReturnType<typeof rig>, seq: number, read: boolean) {
  r.client.frame(frame(seq, { viewerId: r.client.viewerId!, codec: 'jpeg', key: true }))
  if (read) r.client.decoded()
  await settle()
}

test('10 s of frames of which none is read is a failure, counted from the first of them', async () => {
  const r = rig({ codecs: ['jpeg'] })
  await r.open()
  await r.clock.advance(3000)
  await still(r, 1, false)
  await r.clock.advance(9999)
  await still(r, 2, false)
  assert.equal(r.opens(), 1)
  await r.clock.advance(1)
  await still(r, 3, false)
  assert.deepEqual([r.opens(), r.drawn], [2, [1, 2]])
  assert.deepEqual(r.state(), { kind: 'connecting', spaceId: 'app', stalled: true })
})

test('two stream failures with over 10 s of read pictures between them both reopen, also while hidden', async () => {
  for (const visible of [true, false]) {
    const r = rig()
    await r.open()
    r.client.setVisible(visible)
    await r.ended('stream_failed')
    for (let seq = 1; seq <= 7; seq++) {
      await still(r, seq, true)
      await r.clock.advance(2000)
    }
    await r.ended('stream_failed')
    assert.deepEqual([r.opens(), r.state().kind], [3, 'connecting'], visible ? 'visible' : 'hidden')
  }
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

test('time hidden is no time without a picture read: a page that shows again reads its first frame', async () => {
  const r = rig()
  await r.open()
  await r.ended('stream_failed') // one failure is already counted
  const unread = (seq: number) => r.client.frame(frame(seq, { viewerId: r.client.viewerId!, key: true }))
  unread(1)
  r.client.setVisible(false)
  await r.clock.advance(20_000) // and no frame comes meanwhile
  r.client.setVisible(true)
  await r.picture(2)
  assert.deepEqual([r.state().kind, r.drawn.at(-1)], ['live', 2])
})
