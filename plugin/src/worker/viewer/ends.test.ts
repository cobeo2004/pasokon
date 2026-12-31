import { afterEach, assert, test } from 'orca/testing'
import { errorText } from '../../ui/core/result.ts'
import { stopRig, until, type Rig } from '../testing/rig.ts'
import { encode, endedPosts, frame, framePosts, openOk, startViewerRig } from '../testing/fake-stream.ts'

let rig: Rig | null = null
afterEach(async () => {
  await stopRig(rig)
  rig = null
})

test('ended records map every why and each end is posted once to its own panel', async () => {
  const { r, fake: f } = await startViewerRig()
  rig = r
  const rows: ['space_stopped' | 'stream_failed' | 'closing' | 'replaced', string, string, string][] = [
    ['space_stopped', 'space_stopped', 'This computer is no longer running.', 'panel'],
    ['stream_failed', 'stream_failed', 'The picture failed.', 'tab'],
    ['closing', 'sidecar_lost', 'pasokon stopped answering.', 'panel'],
    ['replaced', 'displaced', errorText('viewer_elsewhere'), 'tab']
  ]
  let index = 0
  for (const [recordWhy, why, message, panel] of rows) {
    const id = `v${++index}`
    const { call } = await openOk(r, f, id, { panel })
    call.onData(encode({ type: 'ended', why: recordWhy }))
    await r.clock.advance(0)
    const mine = endedPosts(r).filter((post) => post.payload.viewerId === id)
    assert.deepEqual(mine.map((post) => [post.payload, post.panel]), [[{ viewerId: id, why, message }, panel]], id)
    assert.equal(call.aborted, true)
    call.onData(frame(new Uint8Array([1])))
    call.onEnd()
    await r.clock.advance(0)
    assert.equal(endedPosts(r).filter((post) => post.payload.viewerId === id).length, 1)
    assert.equal(framePosts(r).length, 0)
  }
})

test('a stream closing without ended is stream_failed with a connection', async () => {
  const { r, fake: f } = await startViewerRig()
  rig = r
  const first = await openOk(r, f, 'v1')
  first.call.onEnd()
  await r.clock.advance(0)
  assert.deepEqual(endedPosts(r).map((post) => post.payload), [
    { viewerId: 'v1', why: 'stream_failed', message: 'The picture failed.' }
  ])
})

test('the supervisor losing the daemon posts sidecar_lost before the blocked state', async () => {
  const { r, fake: f } = await startViewerRig()
  rig = r
  const { call } = await openOk(r, f, 'v1', { panel: 'tab' })
  await r.clock.advance(1_000)
  const from = r.worker.posts.length
  r.spawner.children[0]!.child.close(1)
  await until(
    () => r.worker.posts.slice(from).some((post) =>
      post.event === 'state.changed' && (post.payload as { health: { state: string } }).health.state === 'blocked'
    ),
    (found) => found
  )
  const posts = r.worker.posts.slice(from)
  const endedAt = posts.findIndex((post) => post.event === 'viewer.ended')
  const blockedAt = posts.findIndex(
    (post) => post.event === 'state.changed' &&
      (post.payload as { health: { state: string } }).health.state === 'blocked'
  )
  assert.ok(endedAt >= 0 && blockedAt >= 0)
  assert.ok(endedAt < blockedAt, 'sidecar_lost is posted before the new state')
  assert.deepEqual(r.worker.posts[from + endedAt]!.payload, {
    viewerId: 'v1', why: 'sidecar_lost', message: 'pasokon stopped answering.'
  })
  assert.equal(r.worker.posts[from + endedAt]!.panel, 'tab')
  assert.equal(call.aborted, true)
  const before = r.worker.posts.length
  call.onData(frame(new Uint8Array([1])))
  call.onEnd()
  await r.clock.advance(0)
  assert.equal(r.worker.posts.length, before, 'a late record of an old stream posts nothing')
})

test('deactivate aborts the stream and posts nothing', async () => {
  const { r, fake: f } = await startViewerRig()
  rig = r
  const { call } = await openOk(r, f, 'v1')
  const before = r.worker.posts.length
  await r.worker.deactivate()
  assert.equal(call.aborted, true)
  assert.equal(endedPosts(r).length, 0)
  assert.equal(r.worker.posts.length, before)
  await r.daemon.close()
  rig = null
})

test('silence ends timed_out at 7 s and not before; a heartbeat moves the deadline', async () => {
  const { r, fake: f } = await startViewerRig()
  rig = r
  await openOk(r, f, 'v1')
  await r.clock.advance(6_000)
  assert.equal(endedPosts(r).length, 0)
  assert.equal(
    (await r.worker.request('viewer.heartbeat', { viewerId: 'v1', lastSeq: 0, needKey: false })).viewer,
    'live'
  )
  await r.clock.advance(6_999)
  assert.equal(endedPosts(r).length, 0)
  await r.clock.advance(1)
  assert.deepEqual(endedPosts(r).map((post) => [post.payload, post.panel]), [
    [{ viewerId: 'v1', why: 'timed_out', message: 'The picture timed out.' }, 'panel']
  ])
  assert.equal(f.calls[0]!.aborted, true)
})

test('a late record of an old stream posts nothing', async () => {
  const { r, fake: f } = await startViewerRig()
  rig = r
  const first = await openOk(r, f, 'v1', { panel: 'panel' })
  await openOk(r, f, 'v2', { panel: 'panel' })
  const before = framePosts(r).length
  first.call.onData(frame(new Uint8Array([1])))
  first.call.onEnd()
  await r.clock.advance(0)
  assert.equal(framePosts(r).length, before)
  assert.equal(endedPosts(r).filter((post) => post.payload.viewerId === 'v1').length, 0)
})
