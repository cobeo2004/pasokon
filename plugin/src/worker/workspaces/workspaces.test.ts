import { afterEach, assert, test } from 'orca/testing'
import { startWorker, stopRig, until, waitHealth, type Rig } from '../testing/rig.ts'

const row = (id: string, name: string, path: string, hostId: string | null = null) => ({
  id,
  kind: 'worktree',
  name,
  project: null,
  projectId: null,
  path,
  branch: null,
  hostId
})

let rig: Rig | null = null
afterEach(async () => {
  await stopRig(rig)
  rig = null
})

const syncs = (r: Rig) => r.requests().filter((request) => request.path === '/v1/operator/workspaces/sync')

test('a fresh list syncs local workspaces after ready, with complete only for a full non-empty answer', async () => {
  const r = await startWorker({
    workspaceList: {
      workspaces: [
        row('local-a', 'A', '/Users/me/a'),
        row('ssh-b', 'B', '/home/me/b', 'ssh:box'),
        row('local-c', 'C', '/Users/me/c', 'local')
      ],
      truncated: false
    }
  })
  rig = r
  await waitHealth(r)
  await until(() => syncs(r).length, (count) => count >= 1)
  assert.deepEqual(syncs(r)[0]!.body, {
    workspaces: [
      { id: 'local-a', name: 'A', path: '/Users/me/a' },
      { id: 'local-c', name: 'C', path: '/Users/me/c' }
    ],
    complete: true
  })

  r.host.respond('workspace.list', { workspaces: [row('ssh-b', 'B', '/home/me/b', 'ssh:box')], truncated: false })
  await r.worker.emit('workspace.created', {
    workspaceId: 'ws-new',
    workspaceListId: 'ws-new',
    kind: 'worktree',
    path: '/Users/me/new',
    branch: 'main'
  })
  await until(() => syncs(r).length, (count) => count >= 2)
  assert.deepEqual(syncs(r)[1]!.body, { workspaces: [], complete: true })

  r.host.respond('workspace.list', { workspaces: [], truncated: false })
  await r.worker.emit('workspace.created', {
    workspaceId: 'ws-empty',
    workspaceListId: 'ws-empty',
    kind: 'worktree',
    path: '/Users/me/empty',
    branch: 'main'
  })
  await until(() => syncs(r).length, (count) => count >= 3)
  assert.deepEqual(syncs(r)[2]!.body, { workspaces: [], complete: false })

  r.host.respond('workspace.list', {
    workspaces: [row('local-a', 'A', '/Users/me/a')],
    truncated: true
  })
  await r.worker.emit('workspace.created', {
    workspaceId: 'ws-truncated',
    workspaceListId: 'ws-truncated',
    kind: 'worktree',
    path: '/Users/me/t',
    branch: 'main'
  })
  await until(() => syncs(r).length, (count) => count >= 4)
  assert.equal((syncs(r)[3]!.body as { complete: boolean }).complete, false)
})

test('a failed list sends nothing, and a later one syncs again', async () => {
  const r = await startWorker({
    hostResults: {
      'workspace.list': () => {
        throw new Error('host is not answering')
      }
    }
  })
  rig = r
  await waitHealth(r)
  await new Promise<void>((resolve) => setImmediate(resolve))
  assert.equal(syncs(r).length, 0)

  r.host.respond('workspace.list', {
    workspaces: [row('local-a', 'A', '/Users/me/a')],
    truncated: false
  })
  await r.worker.emit('workspace.created', {
    workspaceId: 'ws-a',
    workspaceListId: 'ws-a',
    kind: 'worktree',
    path: '/Users/me/a',
    branch: 'main'
  })
  await until(() => syncs(r).length, (count) => count >= 1)
  assert.deepEqual(syncs(r)[0]!.body, {
    workspaces: [{ id: 'local-a', name: 'A', path: '/Users/me/a' }],
    complete: true
  })
})

test('workspace.removed posts workspaceListId when given, else workspaceId, then lists and syncs', async () => {
  const r = await startWorker({
    workspaceList: {
      workspaces: [row('ws-a', 'A', '/Users/me/a'), row('ws-b', 'B', '/Users/me/b')],
      truncated: false
    }
  })
  rig = r
  await waitHealth(r)
  await until(() => syncs(r).length, (count) => count >= 1)
  const before = r.requests().length
  await r.worker.emit('workspace.removed', {
    workspaceId: 'raw-id',
    workspaceListId: 'list-id',
    kind: 'worktree',
    path: '/Users/me/a'
  })
  await until(() => syncs(r).length, (count) => count >= 2)
  const removed = r.requests().slice(before).find((request) => request.path === '/v1/operator/workspaces/removed')
  assert.deepEqual(removed?.body, { id: 'list-id' })
  await r.worker.emit('workspace.removed', {
    workspaceId: 'raw-id',
    kind: 'worktree',
    path: '/Users/me/b'
  })
  await until(
    () => r.requests().filter((request) => request.path === '/v1/operator/workspaces/removed').length,
    (count) => count >= 2
  )
  const both = r.requests().filter((request) => request.path === '/v1/operator/workspaces/removed')
  assert.deepEqual(both[1]!.body, { id: 'raw-id' })
})

test('the list is refreshed every 5 minutes', async () => {
  const r = await startWorker({
    workspaceList: { workspaces: [row('ws-a', 'A', '/Users/me/a')], truncated: false }
  })
  rig = r
  await waitHealth(r)
  const lists = () => r.host.calls.filter((call) => call.method === 'workspace.list').length
  const start = lists()
  await r.clock.advance(5 * 60_000)
  await until(() => lists(), (count) => count >= start + 1)
  await until(() => syncs(r).length, (count) => count >= 2)
  await r.clock.advance(5 * 60_000)
  await until(() => lists(), (count) => count >= start + 2)
})

test('focused comes from workspace.changed, listing again once when the id is missing', async () => {
  const r = await startWorker({
    workspaceList: {
      workspaces: [row('ws-local', 'Local', '/Users/me/local'), row('ws-ssh', 'Ssh', '/home/me/ssh', 'ssh:box')],
      truncated: false
    }
  })
  rig = r
  await waitHealth(r)
  const lists = () => r.host.calls.filter((call) => call.method === 'workspace.list').length
  const before = lists()
  await r.worker.emit('workspace.changed', {
    context: { workspaceId: 'ws-local', branch: 'main', displayName: 'Local', terminals: [] }
  })
  assert.deepEqual((await r.worker.request('state.get')).focused, {
    id: 'ws-local',
    name: 'Local',
    local: true
  })
  await r.worker.emit('workspace.changed', {
    context: { workspaceId: 'ws-ssh', branch: 'main', displayName: 'Ssh', terminals: [] }
  })
  assert.deepEqual((await r.worker.request('state.get')).focused, {
    id: 'ws-ssh',
    name: 'Ssh',
    local: false
  })

  // A missing focused id lists once and then resolves from the new list.
  r.host.respond('workspace.list', {
    workspaces: [
      row('ws-local', 'Local', '/Users/me/local'),
      row('ws-new', 'New', '/Users/me/new')
    ],
    truncated: false
  })
  await r.worker.emit('workspace.changed', {
    context: { workspaceId: 'ws-new', branch: 'main', displayName: 'New', terminals: [] }
  })
  assert.equal(lists(), before + 1, 'listed again exactly once')
  assert.deepEqual((await r.worker.request('state.get')).focused, {
    id: 'ws-new',
    name: 'New',
    local: true
  })

  await r.worker.emit('workspace.changed', { context: null })
  assert.equal((await r.worker.request('state.get')).focused, null)
})

test('the list is synced again each time the daemon becomes ready', async () => {
  const r = await startWorker({
    workspaceList: { workspaces: [row('ws-a', 'A', '/Users/me/a')], truncated: false }
  })
  rig = r
  await waitHealth(r)
  await until(() => syncs(r).length, (count) => count >= 1)
  r.spawner.children[0]!.child.close(1)
  await r.clock.advance(1000)
  await until(() => r.spawner.children.length, (count) => count >= 2)
  await until(() => syncs(r).length, (count) => count >= 2)
  assert.deepEqual(syncs(r)[1]!.body, syncs(r)[0]!.body)
})
