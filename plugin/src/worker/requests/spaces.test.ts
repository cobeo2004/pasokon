import { afterEach, assert, test } from 'orca/testing'
import { errorText } from '../../ui/core/result.ts'
import { createFakeDaemon } from '../testing/fake-daemon.ts'
import { startWorker, stopRig, waitHealth, type Rig } from '../testing/rig.ts'
import { daemonOrphan, daemonSnapshot, NOW } from '../testing/wire.ts'

let rig: Rig | null = null
afterEach(async () => {
  await stopRig(rig)
  rig = null
})

async function start(options: Parameters<typeof startWorker>[0] = {}): Promise<Rig> {
  rig = await startWorker(options)
  await waitHealth(rig)
  return rig
}

test('space.create sends a local workspace or null, refuses remote and non-local workspaces', async () => {
  const r = await start()
  const created = await r.worker.request('space.create', {
    name: 'Box',
    workspaceId: 'ws-local',
    source: { kind: 'docker' }
  })
  assert.deepEqual(created, { ok: true, value: { spaceId: 'space-created' } })
  const createRequests = () =>
    r.requests().filter((request) => request.path === '/v1/operator/spaces')
  assert.equal(createRequests().length, 1)
  assert.deepEqual(createRequests()[0]!.body, {
    name: 'Box',
    workspace: { id: 'ws-local', name: 'local', path: '/tmp/pasokon-ws' }
  })

  const standalone = await r.worker.request('space.create', {
    name: 'Solo',
    workspaceId: null,
    source: { kind: 'docker' }
  })
  assert.ok(standalone.ok)
  assert.deepEqual(createRequests()[1]!.body, { name: 'Solo', workspace: null })

  const remote = await r.worker.request('space.create', {
    name: 'Far',
    workspaceId: null,
    source: { kind: 'remote', url: 'https://box.example', token: 'REMOTE-TOKEN-SECRET' }
  })
  assert.deepEqual(remote, {
    ok: false,
    error: { code: 'not_supported', message: 'Remote computers are not here yet.' }
  })
  assert.equal(createRequests().length, 2)

  const unknown = await r.worker.request('space.create', {
    name: 'Box',
    workspaceId: 'nope',
    source: { kind: 'docker' }
  })
  assert.deepEqual(unknown, {
    ok: false,
    error: { code: 'no_local_workspace', message: errorText('no_local_workspace') }
  })
  const bad = await r.worker.request('space.create', {
    name: '',
    workspaceId: null,
    source: { kind: 'docker' }
  })
  assert.equal(!bad.ok && bad.error.code, 'invalid_input')
  const long = await r.worker.request('space.create', {
    name: 'x'.repeat(81),
    workspaceId: null,
    source: { kind: 'docker' }
  })
  assert.equal(!long.ok && long.error.code, 'invalid_input')
  const wrong = await r.worker.request('space.create', {
    name: 'Box',
    workspaceId: 4 as unknown as string,
    source: { kind: 'docker' }
  })
  assert.equal(!wrong.ok && wrong.error.code, 'invalid_input')

  r.host.respond('workspace.list', {
    workspaces: [
      {
        id: 'ssh-one',
        kind: 'worktree',
        name: 'Box',
        project: null,
        projectId: null,
        path: '/home/me/box',
        branch: null,
        hostId: 'ssh:box'
      }
    ],
    truncated: false
  })
  await r.worker.emit('workspace.created', {
    workspaceId: 'ssh-one',
    workspaceListId: 'ssh-one',
    kind: 'worktree',
    path: '/home/me/box',
    branch: 'main'
  })
  const ssh = await r.worker.request('space.create', {
    name: 'Box',
    workspaceId: 'ssh-one',
    source: { kind: 'docker' }
  })
  assert.equal(!ssh.ok && ssh.error.code, 'no_local_workspace')
})

test('space.run encodes the id, posts the op, and maps daemon failures without resending', async () => {
  const r = await start()
  const ok = await r.worker.request('space.run', { spaceId: 'space/1', op: 'suspend' })
  assert.deepEqual(ok, { ok: true, value: null })
  const run = r.requests().find((request) => request.path.includes('/run'))
  assert.equal(run?.path, '/v1/operator/spaces/space%2F1/run')
  assert.equal(run?.method, 'POST')
  assert.deepEqual(run?.body, { op: 'suspend' })

  const bad = await r.worker.request('space.run', {
    spaceId: 'app',
    op: 'fly' as unknown as 'start'
  })
  assert.equal(!bad.ok && bad.error.code, 'invalid_input')
  assert.equal(r.requests().filter((request) => request.path.endsWith('/run')).length, 1)

  r.daemon.override = () => ({
    status: 409,
    json: { error: { code: 'space_busy', message: 'Something is running.' } }
  })
  const busy = await r.worker.request('space.run', { spaceId: 'app', op: 'start' })
  assert.deepEqual(busy, {
    ok: false,
    error: { code: 'space_busy', message: 'Something is running.' }
  })

  r.daemon.override = () => ({ hangUp: true })
  const before = r.requests().length
  const gone = await r.worker.request('space.run', { spaceId: 'app', op: 'stop' })
  assert.deepEqual(gone, {
    ok: false,
    error: { code: 'not_ready', message: errorText('not_ready') }
  })
  assert.equal(r.requests().length, before + 1, 'a change is not sent twice')

  r.daemon.override = () => ({ raw: 'nonsense' })
  const nonsense = await r.worker.request('space.run', { spaceId: 'app', op: 'stop' })
  assert.deepEqual(nonsense, {
    ok: false,
    error: { code: 'backend_failed', message: errorText('backend_failed') }
  })

  let chunks = 0
  r.daemon.override = () => {
    chunks += 1
    return { raw: 'x'.repeat(9 * 1024 * 1024) }
  }
  const huge = await r.worker.request('space.run', { spaceId: 'app', op: 'stop' })
  assert.deepEqual(huge, {
    ok: false,
    error: { code: 'backend_failed', message: errorText('backend_failed') }
  })
  assert.equal(chunks, 1)
})

test('orphan.run names a reattached orphan by its label and answers the new id', async () => {
  const daemon = await createFakeDaemon({
    snapshot: daemonSnapshot({
      orphans: [
        daemonOrphan('runtime/1', { name: 'Old Box', power: 'paused', createdAt: NOW }),
        daemonOrphan('runtime-2', { name: 'Second', power: 'running' })
      ]
    })
  })
  const r = await start({ daemon })
  const state = await r.worker.request('state.get')
  assert.equal(state.orphans[0]!.label, 'Old Box')
  assert.equal(state.orphans[0]!.running, false)

  daemon.override = (request) =>
    request.path === '/v1/operator/orphans/runtime%2F1/run'
      ? { json: { spaceId: 'space-9' } }
      : undefined
  const attached = await r.worker.request('orphan.run', { runtimeId: 'runtime/1', op: 'reattach' })
  assert.deepEqual(attached, { ok: true, value: { spaceId: 'space-9' } })
  const attach = r.requests().find((request) => request.path.includes('/orphans/'))
  assert.equal(attach?.path, '/v1/operator/orphans/runtime%2F1/run')
  assert.deepEqual(attach?.body, { op: 'reattach', name: 'Old Box' })

  daemon.override = null
  const stopped = await r.worker.request('orphan.run', { runtimeId: 'runtime-2', op: 'stop' })
  assert.deepEqual(stopped, { ok: true, value: { spaceId: null } })
  const stop = r.requests().filter((request) => request.path.includes('/orphans/')).at(-1)
  assert.deepEqual(stop?.body, { op: 'stop' })

  const missing = await r.worker.request('orphan.run', { runtimeId: 'nope', op: 'reattach' })
  assert.deepEqual(missing, {
    ok: false,
    error: { code: 'space_not_found', message: errorText('space_not_found') }
  })
  const invalid = await r.worker.request('orphan.run', {
    runtimeId: 'r',
    op: 'fly' as unknown as 'stop'
  })
  assert.equal(!invalid.ok && invalid.error.code, 'invalid_input')
})
