import { afterEach, assert, test } from 'orca/testing'
import { errorText } from '../../ui/core/result.ts'
import { createFakeDaemon, type FakeReply } from '../testing/fake-daemon.ts'
import { deferred } from '../testing/fake-stream.ts'
import { createViewerRequests } from './viewer.ts'
import { startWorker, stopRig, until, waitHealth, type Rig } from '../testing/rig.ts'
import { daemonSnapshot, daemonSpace } from '../testing/wire.ts'

let rig: Rig | null = null
afterEach(async () => {
  await stopRig(rig)
  rig = null
})

async function start(): Promise<Rig> {
  const daemon = await createFakeDaemon({
    snapshot: daemonSnapshot({ spaces: [daemonSpace('app')] })
  })
  rig = await startWorker({ daemon })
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

const profileRequests = (r: Rig) => r.requests().filter((request) => /\/profile$/.test(request.path))

test('viewer.close is ok and viewer.heartbeat answers the rev and gone', async () => {
  const r = await start()
  const snapshot = await r.worker.request('state.get')
  assert.deepEqual(
    await r.worker.request('viewer.heartbeat', { viewerId: null, lastSeq: 0, needKey: false }),
    { rev: snapshot.rev, viewer: 'gone' }
  )
  assert.deepEqual(await r.worker.request('viewer.close', { viewerId: 'v1' }), { ok: true, value: null })
})

test('viewer.setProfile posts one after another, refuses another viewer and maps errors', async () => {
  const r = await start()
  const viewerId = await openViewer(r)
  const first = deferred<FakeReply>()
  const seen: unknown[] = []
  r.daemon.override = (request) => {
    if (!request.path.endsWith('/profile')) return undefined
    seen.push(request.body)
    if (seen.length === 1) return first.promise
    return { json: {} }
  }
  const one = r.worker.request('viewer.setProfile', { viewerId, profile: 'idle' })
  const two = r.worker.request('viewer.setProfile', { viewerId, profile: 'tab' })
  await until(() => seen.length, (count) => count >= 1)
  await new Promise<void>((resolve) => setImmediate(resolve))
  assert.equal(seen.length, 1)
  first.resolve({ json: {} })
  assert.deepEqual(await one, { ok: true, value: null })
  assert.deepEqual(await two, { ok: true, value: null })
  assert.deepEqual(seen, [{ profile: 'idle' }, { profile: 'tab' }])
  assert.deepEqual(
    await r.worker.request('viewer.setProfile', { viewerId: 'other', profile: 'tab' }),
    { ok: false, error: { code: 'viewer_gone', message: errorText('viewer_gone') } }
  )
  r.daemon.override = (request) =>
    request.path.endsWith('/profile')
      ? { status: 404, json: { error: { code: 'viewer_gone', message: 'The picture was closed.' } } }
      : undefined
  assert.deepEqual(
    await r.worker.request('viewer.setProfile', { viewerId, profile: 'panel' }),
    { ok: false, error: { code: 'viewer_gone', message: 'The picture was closed.' } }
  )
  assert.equal(profileRequests(r).length, 3)
})

test('a queued setProfile whose viewer ended answers viewer_gone and is not sent', async () => {
  const r = await start()
  const viewerId = await openViewer(r)
  const first = deferred<FakeReply>()
  r.daemon.override = (request) => (request.path.endsWith('/profile') ? first.promise : undefined)
  const one = r.worker.request('viewer.setProfile', { viewerId, profile: 'idle' })
  await until(() => profileRequests(r).length, (count) => count >= 1)
  const two = r.worker.request('viewer.setProfile', { viewerId, profile: 'tab' })
  await r.worker.request('viewer.close', { viewerId })
  first.resolve({ json: {} })
  await one
  assert.deepEqual(await two, {
    ok: false,
    error: { code: 'viewer_gone', message: errorText('viewer_gone') }
  })
  assert.equal(profileRequests(r).length, 1)
})

test('a viewer.open whose page closed during the key check takes no picture away', async () => {
  let opened = 0
  const slot = { open: async () => { opened += 1; return { ok: true, value: { viewerId: 'v1' } } } }
  const requests = createViewerRequests({ slot, client: {}, publisher: {} } as never)
  const input = { spaceId: 'app', profile: 'tab', codecs: ['jpeg'], takeOver: true }
  const page = new AbortController()
  const context = { panel: { id: 'tab' }, signal: page.signal }
  assert.equal((await requests.open(input, context)).ok, true)
  page.abort()
  assert.deepEqual(
    await requests.open(input, context),
    { ok: false, error: { code: 'viewer_gone', message: errorText('viewer_gone') } }
  )
  assert.equal(opened, 1)
})
