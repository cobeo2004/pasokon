// leftOver in the Snapshot and credential.leftOver: keep, delete, names and conditions.

import { afterEach, assert, test } from 'orca/testing'
import { until } from '../testing/rig.ts'
import { parseIndex } from './index-format.ts'
import { startStoreWorker, type StoreRig } from './store-rig.ts'
import {
  ID_A, ID_B, indexJson, loginDraft, loginFields, savedRowJson, secretJson
} from './fixtures.ts'

let current: StoreRig | null = null
afterEach(async () => {
  await current?.stop().catch(() => {})
  current = null
})

const bytesOf = (text: string): number => new TextEncoder().encode(text).length
const ws = (id: string, name: string) => ({
  id, kind: 'worktree', name, project: null, projectId: null,
  path: `/tmp/${id}`, branch: null, hostId: null
})
const fields = loginFields('pw')
const secret = secretJson(fields)
const bytes = bytesOf(secret)
type RowOver = Partial<Omit<Parameters<typeof savedRowJson>[0], 'what' | 'bytes'>>
const row = (over: RowOver) => savedRowJson({ what: loginDraft().what, bytes, ...over })
const snapshotOf = async (r: StoreRig) => (await r.rig.worker.request('state.get')).vault!
const waitLeftOver = async (r: StoreRig, expected: unknown) => {
  await until(
    async () => (await snapshotOf(r)).leftOver,
    (value) => JSON.stringify(value) === JSON.stringify(expected)
  )
}

const rowA = row({ id: ID_A, name: 'A', workspace: { id: 'ws-gone', name: 'Gone' } })
const rowB = row({ id: ID_B, name: 'B', workspace: { id: 'ws-gone', name: 'Gone' } })
const initialGone = {
  credentials: indexJson([rowA, rowB]),
  [`credential:${ID_A}`]: secret,
  [`credential:${ID_B}`]: secret
}

test('leftOver is empty when the list was not loaded, empty or truncated, and lists removed workspaces', async () => {
  for (const [label, options] of [
    ['not loaded', { hostResults: { 'workspace.list': () => { throw new Error('no') } } }],
    ['empty', { workspaceList: { workspaces: [], truncated: false } }],
    ['truncated', { workspaceList: { workspaces: [ws('ws-local', 'local')], truncated: true } }]
  ] as const) {
    const r = await startStoreWorker({ secretsInitial: { ...initialGone }, ...options })
    current = r
    if (label !== 'not loaded') {
      await until(
        () => r.rig.host.calls.filter((call) => call.method === 'workspace.list').length,
        (count) => count >= 1
      )
    }
    await new Promise<void>((resolve) => setImmediate(resolve))
    assert.deepEqual((await snapshotOf(r)).leftOver, [], label)
    await r.stop()
    current = null
  }

  const kept = row({ id: 'e'.repeat(32), name: 'Kept', kept: true, workspace: { id: 'ws-gone', name: 'Gone' } })
  const listed = row({ id: 'f'.repeat(32), name: 'Listed', workspace: { id: 'ws-local', name: 'local' } })
  const other = row({ id: '1'.repeat(32), name: 'Other', workspace: { id: 'ws-z', name: 'Alpha' } })
  const r = await startStoreWorker({
    secretsInitial: {
      credentials: indexJson([rowA, rowB, kept, listed, other]),
      [`credential:${ID_A}`]: secret,
      [`credential:${ID_B}`]: secret
    },
    workspaceList: { workspaces: [ws('ws-local', 'local')], truncated: false }
  })
  current = r
  await waitLeftOver(r, [
    { workspaceId: 'ws-z', workspaceName: 'Alpha', count: 1 },
    { workspaceId: 'ws-gone', workspaceName: 'Gone', count: 2 }
  ])
  await r.stop()
  current = null
})

test('a workspace that comes back is no longer left over, and a new name is written in one write', async () => {
  const r = await startStoreWorker({
    secretsInitial: { ...initialGone },
    workspaceList: { workspaces: [ws('ws-local', 'local')], truncated: false }
  })
  current = r
  await waitLeftOver(r, [{ workspaceId: 'ws-gone', workspaceName: 'Gone', count: 2 }])

  r.rig.host.respond('workspace.list', {
    workspaces: [ws('ws-local', 'local'), ws('ws-gone', 'Back')],
    truncated: false
  })
  const beforeWrites = r.secrets.calls.filter(
    (call) => call.method === 'set' && call.key === 'credentials'
  ).length
  await r.rig.worker.emit('workspace.created', {
    workspaceId: 'ws-gone', workspaceListId: 'ws-gone', kind: 'worktree', path: '/tmp/ws-gone', branch: 'main'
  })
  await waitLeftOver(r, [])
  let index = parseIndex(r.secrets.map.get('credentials') ?? '')!
  for (const item of index.rows) {
    assert.equal(item.state, 'saved')
    if (item.state === 'saved') assert.deepEqual(item.workspace, { id: 'ws-gone', name: 'Back' })
  }
  const writesAfterReturn = r.secrets.calls.filter(
    (call) => call.method === 'set' && call.key === 'credentials'
  ).length
  assert.equal(writesAfterReturn, beforeWrites + 1, 'one write renames both rows')

  const revBefore = (await snapshotOf(r)).rev
  await r.rig.worker.emit('workspace.created', {
    workspaceId: 'ws-gone', workspaceListId: 'ws-gone', kind: 'worktree', path: '/tmp/ws-gone', branch: 'main'
  })
  await new Promise<void>((resolve) => setImmediate(resolve))
  assert.equal(
    r.secrets.calls.filter((call) => call.method === 'set' && call.key === 'credentials').length,
    writesAfterReturn,
    'an equal list writes nothing'
  )
  assert.equal((await snapshotOf(r)).rev, revBefore)
})

test('a renamed listed workspace updates rows in one write, and only when something differs', async () => {
  const listed = row({ id: ID_A, name: 'A', workspace: { id: 'ws-local', name: 'Old' } })
  const r = await startStoreWorker({
    secretsInitial: { credentials: indexJson([listed]), [`credential:${ID_A}`]: secret },
    workspaceList: { workspaces: [ws('ws-local', 'Old')], truncated: false }
  })
  current = r
  await until(
    () => r.rig.host.calls.filter((call) => call.method === 'workspace.list').length,
    (count) => count >= 1
  )
  const beforeRev = (await snapshotOf(r)).rev
  const beforeWrites = r.secrets.calls.filter(
    (call) => call.method === 'set' && call.key === 'credentials'
  ).length
  r.rig.host.respond('workspace.list', {
    workspaces: [ws('ws-local', 'Renamed')],
    truncated: false
  })
  await r.rig.worker.emit('workspace.created', {
    workspaceId: 'ws-local', workspaceListId: 'ws-local', kind: 'worktree', path: '/tmp/ws-local', branch: 'main'
  })
  await until(
    async () => (await r.request('credential.list', {}) as { ok: true; value: { credentials: Array<{ workspace: unknown }> } })
      .value.credentials[0]?.workspace,
    (value) => JSON.stringify(value) === JSON.stringify({ id: 'ws-local', name: 'Renamed' })
  )
  const writes = r.secrets.calls.filter(
    (call) => call.method === 'set' && call.key === 'credentials'
  ).length
  assert.equal(writes, beforeWrites + 1)
  assert.equal((await snapshotOf(r)).rev, beforeRev + 1)
})

test('credential.leftOver keeps or deletes its rows, refuses a workspace still there, and no row is ok', async () => {
  const r = await startStoreWorker({
    secretsInitial: { ...initialGone },
    workspaceList: { workspaces: [ws('ws-local', 'local')], truncated: false }
  })
  current = r
  await waitLeftOver(r, [{ workspaceId: 'ws-gone', workspaceName: 'Gone', count: 2 }])
  const beforeRev = (await snapshotOf(r)).rev
  const kept = await r.request('credential.leftOver', { workspaceId: 'ws-gone', op: 'keep' })
  assert.deepEqual(kept, { ok: true, value: null })
  await waitLeftOver(r, [])
  const index = parseIndex(r.secrets.map.get('credentials') ?? '')!
  for (const item of index.rows) {
    assert.equal(item.state === 'saved' && item.kept, true)
  }
  assert.equal((await snapshotOf(r)).rev, beforeRev + 1)

  const again = await r.request('credential.leftOver', { workspaceId: 'ws-gone', op: 'delete' })
  assert.deepEqual(again, { ok: true, value: null })
  assert.equal(r.secrets.map.get(`credential:${ID_A}`), secret, 'what the person kept stays')
  await r.stop()

  const next = await startStoreWorker({
    secretsInitial: { ...initialGone },
    workspaceList: { workspaces: [ws('ws-local', 'local')], truncated: false }
  })
  current = next
  const deleted = await next.request('credential.leftOver', { workspaceId: 'ws-gone', op: 'delete' })
  assert.deepEqual(deleted, { ok: true, value: null })
  const after = parseIndex(next.secrets.map.get('credentials') ?? '')!
  assert.equal(after.rows.length, 0)
  assert.equal(next.secrets.map.get(`credential:${ID_A}`), undefined)
  assert.equal(next.secrets.map.get(`credential:${ID_B}`), undefined)

  const none = await next.request('credential.leftOver', { workspaceId: 'ws-nobody', op: 'keep' })
  assert.deepEqual(none, { ok: true, value: null })
})

test('leftOver refuses a workspace still listed, a failed list and a truncated list', async () => {
  const listed = row({ id: ID_A, name: 'A', workspace: { id: 'ws-local', name: 'local' } })
  const r = await startStoreWorker({
    secretsInitial: { credentials: indexJson([listed]), [`credential:${ID_A}`]: secret },
    workspaceList: { workspaces: [ws('ws-local', 'local')], truncated: false }
  })
  current = r
  const before = r.secrets.snapshot()
  const still = await r.request('credential.leftOver', { workspaceId: 'ws-local', op: 'keep' })
  assert.equal((still as { ok: boolean }).ok, false)
  assert.equal((still as { error: { code: string } }).error.code, 'invalid_input')
  assert.deepEqual(r.secrets.snapshot(), before)

  r.rig.host.respond('workspace.list', () => { throw new Error('no') })
  const failed = await r.request('credential.leftOver', { workspaceId: 'ws-gone', op: 'keep' })
  assert.deepEqual(failed, {
    ok: false,
    error: { code: 'backend_failed', message: 'Something went wrong with this computer.' }
  })
  r.rig.host.respond('workspace.list', {
    workspaces: [ws('ws-local', 'local')],
    truncated: true
  })
  const truncated = await r.request('credential.leftOver', { workspaceId: 'ws-gone', op: 'delete' })
  assert.deepEqual(truncated, {
    ok: false,
    error: { code: 'backend_failed', message: 'Something went wrong with this computer.' }
  })
  assert.deepEqual(r.secrets.snapshot(), before)
})
