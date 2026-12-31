import { afterEach, assert, test } from 'orca/testing'
import { errorText } from '../../ui/core/result.ts'
import { createFakeDaemon, type FakeDaemon, type FakeReply } from '../testing/fake-daemon.ts'
import { deferred } from '../testing/fake-stream.ts'
import { startWorker, stopRig, until, waitHealth, type Rig } from '../testing/rig.ts'
import { daemonSnapshot, daemonSpace } from '../testing/wire.ts'
import { INPUT_TIMEOUT_MS } from './viewer.ts'

let rig: Rig | null = null
afterEach(async () => {
  await stopRig(rig)
  rig = null
})

async function start(daemon?: FakeDaemon): Promise<Rig> {
  const d =
    daemon ??
    (await createFakeDaemon({ snapshot: daemonSnapshot({ spaces: [daemonSpace('app')] }) }))
  rig = await startWorker({ daemon: d })
  await waitHealth(rig)
  return rig
}

async function openViewer(r: Rig): Promise<string> {
  const answer = await r.worker.request(
    'viewer.open',
    { spaceId: 'app', profile: 'panel', codecs: ['h264', 'jpeg'], takeOver: true },
    { panel: 'panel' }
  )
  assert.ok(answer.ok)
  return answer.value.viewerId
}

const inputRequests = (r: Rig) => r.requests().filter((request) => /\/input$/.test(request.path))

test('viewer requests check their input strictly at the edge, before any daemon work', async () => {
  const r = await start()
  const before = r.requests().length
  const base = { spaceId: 'app', profile: 'tab', codecs: ['h264'], takeOver: true }
  const bad: [string, unknown][] = [
    ['viewer.open', { ...base, profile: 'huge' }],
    ['viewer.open', { ...base, codecs: [] }],
    ['viewer.open', { ...base, codecs: ['png'] }],
    ['viewer.open', { ...base, codecs: ['h264', 'h264'] }],
    ['viewer.open', { ...base, takeOver: 'yes' }],
    ['viewer.open', { ...base, spaceId: '' }],
    ['viewer.setProfile', { viewerId: 'v1', profile: 'huge' }],
    ['viewer.setProfile', { viewerId: '', profile: 'tab' }],
    ['viewer.close', { viewerId: 5 }],
    ['viewer.close', { viewerId: '' }],
    ['viewer.input', { viewerId: 'v1', epoch: -1, events: [] }],
    ['viewer.input', { viewerId: 'v1', epoch: 1.5, events: [] }],
    ['viewer.input', { viewerId: 'v1', epoch: 1, events: new Array(65).fill({ kind: 'move', x: 0, y: 0, mods: [] }) }],
    ['viewer.input', { viewerId: 'v1', epoch: 1, events: [{ kind: 'move', x: 0, y: 0, mods: ['broken'] }] }],
    ['viewer.input', { viewerId: 'v1', epoch: 1, events: [{ kind: 'nope' }] }],
    ['viewer.input', { viewerId: 'v1', epoch: 1, events: [{ kind: 'move', x: 1.01, y: 0, mods: [] }] }],
    ['viewer.input', { viewerId: 'v1', epoch: 1, events: [{ kind: 'move', x: 0, y: -0.01, mods: [] }] }],
    ['viewer.input', { viewerId: 'v1', epoch: 1, events: [{ kind: 'move', x: 0, y: 0, mods: [], extra: true }] }],
    ['viewer.input', { viewerId: 'v1', epoch: 1, events: [{ kind: 'scroll', x: 0, y: 0, dx: 100_001, dy: 0, mods: [] }] }],
    ['viewer.input', { viewerId: 'v1', epoch: 1, events: [{ kind: 'scroll', x: 0, y: 0, dx: 0, dy: -100_001, mods: [] }] }],
    ['viewer.input', { viewerId: 'v1', epoch: 1, events: [{ kind: 'key', key: 'a'.repeat(65), code: 'KeyA', down: true, repeat: false, mods: [] }] }],
    ['viewer.input', { viewerId: 'v1', epoch: 1, events: [{ kind: 'key', key: 'a', code: 'A'.repeat(65), down: true, repeat: false, mods: [] }] }],
    ['viewer.input', { viewerId: 'v1', epoch: 1, events: [{ kind: 'key', key: 'a', code: 'KeyA', down: true, repeat: false, mods: [] , extra: 1 }] }],
    ['viewer.input', { viewerId: 'v1', epoch: 1, events: [{ kind: 'button', button: 'side', down: true, x: 0, y: 0, mods: [] }] }]
  ]
  for (const [name, input] of bad) {
    const answer = await r.worker.request(name as 'viewer.open', input as never)
    assert.deepEqual(
      answer,
      { ok: false, error: { code: 'invalid_input', message: errorText('invalid_input') } },
      name
    )
  }
  assert.equal(r.requests().length, before)
  assert.deepEqual(
    await r.worker.request('viewer.setProfile', { viewerId: 'not-ours', profile: 'tab' }),
    { ok: false, error: { code: 'viewer_gone', message: errorText('viewer_gone') } }
  )
  assert.deepEqual(
    await r.worker.request('viewer.input', { viewerId: 'not-ours', epoch: 1, events: [] }),
    { ok: false, error: { code: 'viewer_gone', message: errorText('viewer_gone') } }
  )
  assert.equal(r.requests().length, before)
})

test('viewer.input validates daemon limits at the edges and accepts the boundary values', async () => {
  const r = await start()
  const viewerId = await openViewer(r)
  const answer = await r.worker.request('viewer.input', {
    viewerId,
    epoch: 2,
    events: [
      { kind: 'move', x: 0, y: 1, mods: [] },
      { kind: 'scroll', x: 0.5, y: 0.5, dx: 100_000, dy: -100_000, mods: ['shift'] },
      { kind: 'key', key: '😀'.repeat(64), code: 'x'.repeat(64), down: true, repeat: false, mods: [] }
    ]
  })
  assert.deepEqual(answer, { ok: true, value: null })
  assert.deepEqual(inputRequests(r).at(-1)?.body, {
    epoch: 2,
    events: [
      { kind: 'move', x: 0, y: 1, mods: [] },
      { kind: 'scroll', x: 0.5, y: 0.5, dx: 100_000, dy: -100_000, mods: ['shift'] },
      { kind: 'key', key: '😀'.repeat(64), code: 'x'.repeat(64), down: true, repeat: false, mods: [] }
    ]
  })
  const tooLong = await r.worker.request('viewer.input', {
    viewerId,
    epoch: 2,
    events: [{ kind: 'key', key: '😀'.repeat(65), code: 'KeyA', down: true, repeat: false, mods: [] }]
  })
  assert.equal(!tooLong.ok && tooLong.error.code, 'invalid_input')
  assert.equal(inputRequests(r).length, 1)
})

test('input batches go to the daemon one after another in order, and an empty batch is sent too', async () => {
  const daemon = await createFakeDaemon({ snapshot: daemonSnapshot({ spaces: [daemonSpace('app')] }) })
  const r = await start(daemon)
  const viewerId = await openViewer(r)
  const first = deferred<FakeReply>()
  const seen: unknown[] = []
  daemon.override = (request) => {
    if (!request.path.endsWith('/input')) return undefined
    seen.push(request.body)
    if (seen.length === 1) return first.promise
    return { json: {} }
  }
  const one = r.worker.request('viewer.input', {
    viewerId, epoch: 1, events: [{ kind: 'move', x: 0.1, y: 0.2, mods: [] }]
  })
  const two = r.worker.request('viewer.input', { viewerId, epoch: 1, events: [] })
  await until(() => seen.length, (count) => count >= 1)
  await new Promise<void>((resolve) => setImmediate(resolve))
  assert.equal(seen.length, 1, 'the second batch waits for the first')
  first.resolve({ json: {} })
  assert.deepEqual(await one, { ok: true, value: null })
  assert.deepEqual(await two, { ok: true, value: null })
  assert.equal(seen.length, 2)
  assert.deepEqual(seen[1], { epoch: 1, events: [] })
  assert.deepEqual(seen[0], { epoch: 1, events: [{ kind: 'move', x: 0.1, y: 0.2, mods: [] }] })
})

test('a queued batch whose viewer ended answers viewer_gone and is never sent', async () => {
  const daemon = await createFakeDaemon({ snapshot: daemonSnapshot({ spaces: [daemonSpace('app')] }) })
  const r = await start(daemon)
  const viewerId = await openViewer(r)
  const first = deferred<FakeReply>()
  daemon.override = (request) => (request.path.endsWith('/input') ? first.promise : undefined)
  const one = r.worker.request('viewer.input', {
    viewerId, epoch: 1, events: [{ kind: 'move', x: 0.1, y: 0.2, mods: [] }]
  })
  await until(() => inputRequests(r).length, (count) => count >= 1)
  const two = r.worker.request('viewer.input', { viewerId, epoch: 1, events: [] })
  assert.deepEqual(await r.worker.request('viewer.close', { viewerId }), { ok: true, value: null })
  first.resolve({ json: {} })
  assert.deepEqual(await one, { ok: true, value: null })
  assert.deepEqual(await two, { ok: false, error: { code: 'viewer_gone', message: errorText('viewer_gone') } })
  assert.equal(inputRequests(r).length, 1, 'the second batch was not sent')
})

test('input maps stale_lease and 404 viewer_gone through the error table, and gives up after 10 s', async () => {
  const daemon = await createFakeDaemon({ snapshot: daemonSnapshot({ spaces: [daemonSpace('app')] }) })
  const r = await start(daemon)
  const viewerId = await openViewer(r)
  daemon.override = (request) =>
    request.path.endsWith('/input')
      ? { status: 409, json: { error: { code: 'stale_lease', message: 'The lease has changed.' } } }
      : undefined
  assert.deepEqual(
    await r.worker.request('viewer.input', { viewerId, epoch: 1, events: [] }),
    { ok: false, error: { code: 'stale_lease', message: 'The lease has changed.' } }
  )
  daemon.override = (request) =>
    request.path.endsWith('/input')
      ? { status: 404, json: { error: { code: 'viewer_gone', message: 'The picture was closed.' } } }
      : undefined
  assert.deepEqual(
    await r.worker.request('viewer.input', { viewerId, epoch: 1, events: [] }),
    { ok: false, error: { code: 'viewer_gone', message: 'The picture was closed.' } }
  )
  daemon.override = (request) => (request.path.endsWith('/input') ? new Promise(() => {}) : undefined)
  const before = inputRequests(r).length
  const pending = r.worker.request('viewer.input', { viewerId, epoch: 1, events: [] })
  await until(() => inputRequests(r).length, (count) => count > before)
  await r.clock.advance(INPUT_TIMEOUT_MS - 1)
  let settled = false
  void pending.then(() => { settled = true })
  await new Promise<void>((resolve) => setImmediate(resolve))
  assert.equal(settled, false)
  await r.clock.advance(1)
  assert.deepEqual(await pending, {
    ok: false,
    error: { code: 'not_ready', message: errorText('not_ready') }
  })
})
