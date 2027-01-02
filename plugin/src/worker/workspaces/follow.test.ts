// List answers and syncs that overlap: an older one must never undo a newer one.
import { assert, test } from 'orca/testing'
import type { OrcaWorkerApi } from 'orca/worker'
import { fakeClock, settle } from '../../ui/testing/fake-clock.ts'
import type { Client } from '../daemon/client.ts'
import { realDeps } from '../deps.ts'
import { followWorkspaces } from './follow.ts'
import { createWorkspaces } from './list.ts'

const row = (id: string) => ({
  id,
  kind: 'worktree',
  name: id,
  projectId: 'p1',
  path: `/w/${id}`,
  branch: null,
  hostId: 'local'
})
const answer = (...ids: string[]) => ({ workspaces: ids.map(row), truncated: false })

function setup() {
  const lists: ((value: unknown) => void)[] = []
  const syncs: { ids: string[]; done: () => void }[] = []
  const orca = {
    host: { call: () => new Promise((resolve) => lists.push(resolve)) },
    events: { on: () => {} }
  } as unknown as OrcaWorkerApi
  const client = {
    ready: () => true,
    post: (_path: string, body: { workspaces: { id: string }[] }) =>
      new Promise((resolve) =>
        syncs.push({
          ids: body.workspaces.map((entry) => entry.id),
          done: () => resolve({ ok: true, body: {} })
        })
      )
  } as unknown as Client
  const workspaces = createWorkspaces(orca, { onChange: () => {} })
  const follow = followWorkspaces({
    orca,
    deps: { ...realDeps(), clock: fakeClock(0) },
    client,
    workspaces,
    onChange: () => {}
  })
  return { lists, syncs, workspaces, follow }
}

test('an older list that answers last is dropped, not synced as complete', async () => {
  const { lists, syncs, workspaces, follow } = setup()
  void follow.refreshAndSync()
  void follow.refreshAndSync()
  lists[1]!(answer('a', 'new'))
  await settle()
  syncs[0]!.done()
  lists[0]!(answer('a'))
  await settle()
  assert.deepEqual(syncs.map((sync) => sync.ids), [['a', 'new']])
  assert.ok(workspaces.findLocal('new'))
})

test('a newer list waits for the sync before it, and only the newest one goes out', async () => {
  const { lists, syncs, follow } = setup()
  for (let i = 0; i < 3; i++) void follow.refreshAndSync()
  lists[0]!(answer('a'))
  await settle()
  lists[1]!(answer('a', 'b'))
  lists[2]!(answer('a', 'b', 'c'))
  await settle()
  assert.equal(syncs.length, 1)
  syncs[0]!.done()
  await settle()
  assert.deepEqual(syncs.map((sync) => sync.ids), [['a'], ['a', 'b', 'c']])
})

test('a newer list that a request asked for is synced, though the event asked for an older one', async () => {
  const { lists, syncs, workspaces, follow } = setup()
  void follow.refreshAndSync()
  void workspaces.refresh()
  lists[1]!(answer('a', 'new'))
  await settle()
  lists[0]!(answer('a'))
  await settle()
  assert.deepEqual(syncs.map((sync) => sync.ids), [['a', 'new']])
})
