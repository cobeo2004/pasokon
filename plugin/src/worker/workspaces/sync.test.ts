import { assert, test } from 'orca/testing'
import type { Client } from '../daemon/client.ts'
import { TIMEOUTS } from '../daemon/client.ts'
import type { ListResult, WorkspaceRow } from './list.ts'
import { removeWorkspace, syncBody, syncWorkspaces } from './sync.ts'

const local = (id: string): WorkspaceRow => ({
  id,
  name: `name-${id}`,
  path: `/Users/me/${id}`,
  hostId: null,
  projectId: null,
  local: true
})

const remote = (id: string): WorkspaceRow => ({
  id,
  name: `name-${id}`,
  path: `/home/me/${id}`,
  hostId: 'ssh:box',
  projectId: null,
  local: false
})

const result = (over: Partial<ListResult> = {}): ListResult => ({
  workspaces: [local('a'), remote('b'), local('c')],
  wholeCount: 3,
  truncated: false,
  ...over
})

test('sync sends local workspaces, and complete only when not truncated and the whole answer has a row', () => {
  assert.deepEqual(syncBody(result()), {
    workspaces: [
      { id: 'a', name: 'name-a', path: '/Users/me/a' },
      { id: 'c', name: 'name-c', path: '/Users/me/c' }
    ],
    complete: true
  })
  assert.equal(syncBody(result({ truncated: true })).complete, false)
  assert.equal(syncBody(result({ wholeCount: 0, workspaces: [] })).complete, false)
  assert.equal(
    syncBody(result({ workspaces: [remote('b')], wholeCount: 1 })).complete,
    true,
    'the whole answer has a row'
  )
  assert.deepEqual(syncBody(result({ workspaces: [remote('b')], wholeCount: 1 })).workspaces, [])
})

test('sync and remove post to the operator routes with the change timeout', async () => {
  const calls: { method: string; path: string; body: unknown; timeout: number }[] = []
  const client: Client = {
    ready: () => true,
    port: () => null,
    async get() {
      return { ok: true, body: {} }
    },
    async post(path, body, timeoutMs = TIMEOUTS.change) {
      calls.push({ method: 'POST', path, body, timeout: timeoutMs })
      return { ok: true, body: { removed: [] } }
    },
    async put() {
      return { ok: true, body: {} }
    }
  }
  assert.equal(await syncWorkspaces(client, result()), true)
  assert.equal(await removeWorkspace(client, 'ws-9'), true)
  assert.deepEqual(calls[0], {
    method: 'POST',
    path: '/workspaces/sync',
    body: syncBody(result()),
    timeout: TIMEOUTS.change
  })
  assert.deepEqual(calls[1], {
    method: 'POST',
    path: '/workspaces/removed',
    body: { id: 'ws-9' },
    timeout: TIMEOUTS.change
  })
})
