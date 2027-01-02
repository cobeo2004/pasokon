// A saved row's version: 1 on a new credential, one more for every later save, and nothing else.

import { afterEach, assert, test } from 'orca/testing'
import { until } from '../testing/rig.ts'
import { parseIndex, type SavedRow } from './index-format.ts'
import { startStoreWorker, type StoreRig } from './store-rig.ts'
import {
  DRAFT_ID, ID_A, ID_B, draftJson, indexJson, loginDraft, loginFields,
  savedRowJson, secretJson
} from './fixtures.ts'

let current: StoreRig | null = null
afterEach(async () => {
  await current?.stop().catch(() => {})
  current = null
})

const bytesOf = (text: string): number => new TextEncoder().encode(text).length
const secret = secretJson(loginFields('pw'))
const firstRow = (r: StoreRig): SavedRow => {
  const index = parseIndex(r.secrets.map.get('credentials') ?? '')
  assert.ok(index !== null, 'the index parses')
  const row = index!.rows[0]!
  assert.equal(row.state, 'saved')
  return row as SavedRow
}
const ws = (id: string, name: string) => ({
  id, kind: 'worktree', name, project: null, projectId: null,
  path: `/tmp/${id}`, branch: null, hostId: null
})

test('a new credential is version 1, every later save adds 1, and the list never carries it', async () => {
  const r = await startStoreWorker({})
  current = r
  const seedDraft = (fields: unknown) => r.secrets.map.set('draft:0', draftJson(DRAFT_ID, fields))
  seedDraft({ kind: 'login', password: 'pw' })
  const created = await r.request('credential.save', {
    id: null, draft: loginDraft(), secretsId: DRAFT_ID
  }) as { ok: true; value: { id: string } }
  assert.equal(created.ok, true)
  const id = created.value.id
  assert.equal(firstRow(r).version, 1)

  const renamed = await r.request('credential.save', {
    id, draft: loginDraft({ name: 'Renamed' }), secretsId: null
  })
  assert.deepEqual(renamed, { ok: true, value: { id } })
  assert.equal(firstRow(r).version, 2)

  seedDraft({ kind: 'login', password: 'new-password' })
  const changedOnlySecret = await r.request('credential.save', {
    id, draft: loginDraft({ name: 'Renamed' }), secretsId: DRAFT_ID
  })
  assert.deepEqual(changedOnlySecret, { ok: true, value: { id } })
  assert.equal(firstRow(r).version, 3)

  r.secrets.map.delete(`credential:${id}`)
  seedDraft({ kind: 'login', password: 'repaired' })
  const repaired = await r.request('credential.save', {
    id, draft: loginDraft({ name: 'Renamed' }), secretsId: DRAFT_ID
  })
  assert.deepEqual(repaired, { ok: true, value: { id } })
  assert.equal(firstRow(r).version, 4)
  assert.equal(
    JSON.parse(r.secrets.map.get(`credential:${id}`) ?? '{}').fields.password,
    'repaired'
  )

  const list = await r.request('credential.list', {}) as {
    ok: true; value: { credentials: Record<string, unknown>[] }
  }
  assert.equal(list.ok, true)
  assert.equal(Object.hasOwn(list.value.credentials[0]!, 'version'), false)
  assert.equal(JSON.stringify(list).includes('"version"'), false)
})

test('lastUsed, kept and a workspace new name do not change a row version', async () => {
  const listed = savedRowJson({
    id: ID_A,
    version: 2,
    name: 'A',
    workspace: { id: 'ws-local', name: 'Old' },
    lastUsed: { at: 42, target: 'https://example.com' },
    what: loginDraft().what,
    bytes: bytesOf(secret)
  })
  const gone = savedRowJson({
    id: ID_B,
    version: 3,
    name: 'B',
    workspace: { id: 'ws-gone', name: 'Gone' },
    kept: false,
    lastUsed: { at: 7, target: 'https://other.example' },
    what: loginDraft().what,
    bytes: bytesOf(secret)
  })
  const r = await startStoreWorker({
    secretsInitial: {
      credentials: indexJson([listed, gone]),
      [`credential:${ID_A}`]: secret,
      [`credential:${ID_B}`]: secret
    },
    workspaceList: { workspaces: [ws('ws-local', 'Old')], truncated: false }
  })
  current = r
  await until(
    () => r.rig.host.calls.filter((call) => call.method === 'workspace.list').length,
    (count) => count >= 1
  )

  r.rig.host.respond('workspace.list', {
    workspaces: [ws('ws-local', 'New')],
    truncated: false
  })
  await r.rig.worker.emit('workspace.created', {
    workspaceId: 'ws-local', workspaceListId: 'ws-local', kind: 'worktree', path: '/tmp/ws-local', branch: 'main'
  })
  await until(
    async () => {
      const answer = await r.request('credential.list', {}) as {
        ok: true; value: { credentials: Array<{ id: string; workspace: unknown }> }
      }
      return answer.value.credentials.find((item) => item.id === ID_A)?.workspace
    },
    (value) => JSON.stringify(value) === JSON.stringify({ id: 'ws-local', name: 'New' })
  )
  const afterRename = parseIndex(r.secrets.map.get('credentials') ?? '')!
  const rowA = afterRename.rows.find((row) => row.id === ID_A) as SavedRow
  assert.equal(rowA.version, 2)
  assert.deepEqual(rowA.lastUsed, { at: 42, target: 'https://example.com' })
  assert.deepEqual(rowA.workspace, { id: 'ws-local', name: 'New' })

  const kept = await r.request('credential.leftOver', { workspaceId: 'ws-gone', op: 'keep' })
  assert.deepEqual(kept, { ok: true, value: null })
  const afterKeep = parseIndex(r.secrets.map.get('credentials') ?? '')!
  const rowB = afterKeep.rows.find((row) => row.id === ID_B) as SavedRow
  assert.equal(rowB.version, 3)
  assert.equal(rowB.kept, true)
  assert.deepEqual(rowB.lastUsed, { at: 7, target: 'https://other.example' })
})
