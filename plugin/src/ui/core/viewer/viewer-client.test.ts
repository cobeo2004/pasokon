import { assert, test } from 'orca/testing'
import type { Result } from '../../../protocol.ts'
import { settle } from '../../testing/fake-clock.ts'
import { frame } from '../../testing/frames.ts'
import { deferred, rig, shown, tookOver } from '../../testing/viewer-rig.ts'
import { done, fail } from '../result.ts'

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

test('a displaced viewer never takes the picture back by itself', async () => {
  const r = rig()
  await r.open()
  await r.picture(1)
  await r.ended('displaced')
  assert.deepEqual(r.state(), { kind: 'ended', spaceId: 'app', why: 'displaced', message: 'ended: displaced' })
  assert.equal(r.client.viewerId, null)
  r.answers['viewer.open'] = () => fail('viewer_elsewhere', 'Showing elsewhere.')
  r.client.setVisible(false)
  await r.clock.advance(60_000)
  r.client.setVisible(true)
  await r.see(shown(5))
  await r.clock.advance(60_000)
  assert.ok(r.opens() > 1, 'it asks again')
  assert.ok(tookOver(r).slice(1).every((takeOver) => !takeOver), 'and takes nothing over')
  assert.equal(r.state().kind, 'ended')
  assert.deepEqual(r.sent('viewer.close'), [], 'it is gone already')
  await r.open()
  assert.equal(tookOver(r).at(-1), true, 'Show here')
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

test('dispose closes the viewer and stops the heartbeats', async () => {
  const r = rig()
  await r.open()
  r.client.dispose()
  await r.clock.advance(20_000)
  assert.deepEqual(r.sent('viewer.close'), [{ viewerId: 'v1' }])
  assert.deepEqual(r.sent('viewer.heartbeat'), [])
  assert.equal(r.clock.pending(), 0)
})
