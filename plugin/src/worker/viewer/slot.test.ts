import { afterEach, assert, test } from 'orca/testing'
import { errorText } from '../../ui/core/result.ts'
import { startWorker, stopRig, until, type Rig } from '../testing/rig.ts'
import { beginOpen, encode, endedPosts, frame, framePosts, join, openOk, opened, startViewerRig } from '../testing/fake-stream.ts'
import { daemonSnapshot, daemonSpace } from '../testing/wire.ts'
import { OPEN_WAIT_MS } from './slot.ts'

let rig: Rig | null = null
afterEach(async () => {
  await stopRig(rig)
  rig = null
})

test('open refuses in order: input, daemon not ready, Space unknown or not running, then viewer_elsewhere', async () => {
  const notReady = await startWorker({ spawnBehavior: { kind: 'silent' } })
  rig = notReady
  const invalid = await notReady.worker.request('viewer.open', {
    spaceId: 'app', profile: 'huge', codecs: ['h264'], takeOver: true
  } as never)
  assert.deepEqual(invalid, {
    ok: false, error: { code: 'invalid_input', message: errorText('invalid_input') }
  })
  assert.deepEqual(
    await notReady.worker.request('viewer.open', {
      spaceId: 'app', profile: 'tab', codecs: ['h264'], takeOver: true
    }),
    { ok: false, error: { code: 'not_ready', message: errorText('not_ready') } }
  )
  await stopRig(rig)
  rig = null

  const started = await startViewerRig({
    snapshot: daemonSnapshot({
      spaces: [daemonSpace('app'), daemonSpace('down', { status: { kind: 'stopped' } })]
    })
  })
  const { r, fake: f, daemon } = started
  rig = r
  assert.deepEqual(
    await r.worker.request('viewer.open', { spaceId: 'nope', profile: 'tab', codecs: ['h264'], takeOver: true }),
    { ok: false, error: { code: 'space_not_found', message: errorText('space_not_found') } }
  )
  assert.deepEqual(
    await r.worker.request('viewer.open', { spaceId: 'down', profile: 'tab', codecs: ['h264'], takeOver: true }),
    { ok: false, error: { code: 'space_not_running', message: errorText('space_not_running') } }
  )
  assert.equal(f.calls.length, 0)

  await openOk(r, f, 'v1', { panel: 'panel' })
  daemon.update({ spaces: [daemonSpace('app', { status: { kind: 'stopped' } })] })
  await until(() => r.worker.request('state.get'), (snapshot) => snapshot.spaces[0]?.status.kind === 'stopped')
  assert.deepEqual(
    await r.worker.request(
      'viewer.open',
      { spaceId: 'app', profile: 'tab', codecs: ['h264'], takeOver: true },
      { panel: 'tab' }
    ),
    { ok: false, error: { code: 'space_not_running', message: errorText('space_not_running') } }
  )
  assert.equal(endedPosts(r).length, 0)
  assert.equal(
    (await r.worker.request('viewer.heartbeat', { viewerId: 'v1', lastSeq: 0, needKey: false })).viewer,
    'live'
  )
})

test('another panel without takeOver gets viewer_elsewhere; with takeOver it displaces and is told once', async () => {
  const { r, fake: f } = await startViewerRig()
  rig = r
  await openOk(r, f, 'v1', { panel: 'panel' })
  const refused = await r.worker.request(
    'viewer.open',
    { spaceId: 'app', profile: 'tab', codecs: ['h264'], takeOver: false },
    { panel: 'tab' }
  )
  assert.deepEqual(refused, {
    ok: false,
    error: { code: 'viewer_elsewhere', message: errorText('viewer_elsewhere') }
  })
  assert.equal(f.calls.length, 1)
  assert.equal(endedPosts(r).length, 0)

  await openOk(r, f, 'v2', { panel: 'tab', profile: 'tab', takeOver: true })
  assert.equal(f.calls[0]!.aborted, true)
  assert.deepEqual(endedPosts(r).map((post) => [post.payload, post.panel]), [
    [
      { viewerId: 'v1', why: 'displaced', message: errorText('viewer_elsewhere') },
      'panel'
    ]
  ])
  assert.equal(
    (await r.worker.request('viewer.heartbeat', { viewerId: 'v1', lastSeq: 0, needKey: false })).viewer,
    'gone'
  )
  assert.equal(
    (await r.worker.request('viewer.heartbeat', { viewerId: 'v2', lastSeq: 0, needKey: false })).viewer,
    'live'
  )
})

test('the same panel replaces without a word, and a replaced opening answers viewer_gone', async () => {
  const { r, fake: f } = await startViewerRig()
  rig = r
  await openOk(r, f, 'v1', { panel: 'panel' })
  await openOk(r, f, 'v2', { panel: 'panel', takeOver: false })
  assert.equal(f.calls[0]!.aborted, true)
  assert.equal(endedPosts(r).length, 0)

  const pending = await beginOpen(r, f, { panel: 'panel' })
  const replaced = await beginOpen(r, f, { panel: 'panel', takeOver: false })
  assert.deepEqual(await pending.answer, {
    ok: false,
    error: { code: 'viewer_gone', message: errorText('viewer_gone') }
  })
  assert.equal(pending.call.aborted, true)
  assert.equal(endedPosts(r).length, 0)
  replaced.call.onHead(200)
  replaced.call.onData(opened('v3'))
  assert.ok((await replaced.answer).ok)
})

test('a viewer still opening is not silent: another panel without takeOver is refused', async () => {
  const { r, fake: f } = await startViewerRig()
  rig = r
  const first = await beginOpen(r, f, { panel: 'panel' })
  const refused = await r.worker.request(
    'viewer.open',
    { spaceId: 'app', profile: 'tab', codecs: ['h264'], takeOver: false },
    { panel: 'tab' }
  )
  assert.deepEqual(refused, {
    ok: false,
    error: { code: 'viewer_elsewhere', message: errorText('viewer_elsewhere') }
  })
  const taking = await beginOpen(r, f, { panel: 'tab', takeOver: true })
  assert.deepEqual(await first.answer, {
    ok: false,
    error: { code: 'viewer_gone', message: errorText('viewer_gone') }
  })
  assert.equal(first.call.aborted, true)
  assert.equal(endedPosts(r).length, 0)
  taking.call.onHead(200)
  taking.call.onData(opened('v2'))
  assert.ok((await taking.answer).ok)
})

test('a 20 s open without opened aborts and answers backend_failed, while 19,999 ms does not', async () => {
  const { r, fake: f } = await startViewerRig()
  rig = r
  const pending = await beginOpen(r, f)
  pending.call.onHead(200)
  await r.clock.advance(OPEN_WAIT_MS - 1)
  let settled = false
  void pending.answer.then(() => { settled = true })
  for (let i = 0; i < 8; i++) await new Promise<void>((resolve) => setImmediate(resolve))
  assert.equal(settled, false)
  await r.clock.advance(1)
  assert.deepEqual(await pending.answer, {
    ok: false,
    error: { code: 'backend_failed', message: errorText('backend_failed') }
  })
  assert.equal(pending.call.aborted, true)
  const again = await beginOpen(r, f)
  again.call.onHead(200)
  again.call.onData(opened('v2'))
  assert.ok((await again.answer).ok)
})

test('a JSON error is freed and answered through the error table; broken bytes answer backend_failed', async () => {
  const { r, fake: f } = await startViewerRig()
  rig = r
  const first = await beginOpen(r, f)
  first.call.onHead(409)
  first.call.onData(new TextEncoder().encode(JSON.stringify({
    error: { code: 'space_not_running', message: 'Not running.' }
  })))
  first.call.onEnd()
  assert.deepEqual(await first.answer, {
    ok: false,
    error: { code: 'space_not_running', message: 'Not running.' }
  })
  assert.equal(first.call.aborted, true)

  const second = await beginOpen(r, f)
  second.call.onHead(200)
  second.call.onData(encode({ type: 'frame', epoch: 1, codec: 'h264', key: true, width: 1, height: 1, timestampUs: 1 }))
  assert.deepEqual(await second.answer, {
    ok: false,
    error: { code: 'backend_failed', message: errorText('backend_failed') }
  })
  assert.equal(second.call.aborted, true)
})

test('the open answer leaves before the first frame is posted', async () => {
  const { r, fake: f } = await startViewerRig()
  rig = r
  const pending = await beginOpen(r, f)
  pending.call.onHead(200)
  pending.call.onData(join([opened('v1'), frame(new Uint8Array([9, 8, 7]), { key: true })]))
  assert.deepEqual(await pending.answer, { ok: true, value: { viewerId: 'v1' } })
  assert.equal(framePosts(r).length, 0, 'no frame before the answer')
  await r.clock.advance(0)
  const posts = framePosts(r)
  assert.equal(posts.length, 1)
  assert.deepEqual(posts[0]!.payload.seq, 1)
  assert.deepEqual(posts[0]!.panel, 'panel')
})
