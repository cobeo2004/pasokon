// What a full list, a late draft, a workspace that is back and a silent workspace list do to the vault.

import { afterEach, assert, test } from 'orca/testing'
import { DRAFT_STALE_MS, NO_ROOM_MESSAGE } from '../../vault-protocol.ts'
import { until } from '../testing/rig.ts'
import { normalizeHost, normalizeOrigin } from './addresses.ts'
import {
  DRAFT_ID, ID_A, ID_B, OTHER_ID, draftJson, envDraft, indexJson, loginDraft, loginFields, savedRowJson, secretJson
} from './fixtures.ts'
import { INDEX_KEY, parseIndex } from './index-format.ts'
import { startStoreWorker, type StoreRig } from './store-rig.ts'

let current: StoreRig | null = null
afterEach(async () => {
  await current?.stop().catch(() => {})
  current = null
})

const secret = secretJson(loginFields('pw'))
const bytes = new TextEncoder().encode(secret).length
const ws = (id: string, name = id) => ({
  id, kind: 'worktree', name, project: null, projectId: null, path: `/tmp/${id}`, branch: null, hostId: null
})
const gone = (id: string, name: string, kept = false) =>
  savedRowJson({ id, name, kept, bytes, what: loginDraft().what, workspace: { id: 'ws-gone', name: 'Gone' } })
const listOf = (...rows: ReturnType<typeof ws>[]) => ({ workspaces: rows, truncated: false })
const savedIds = (r: StoreRig) => parseIndex(r.secrets.map.get(INDEX_KEY) ?? '')!.rows.map((row) => row.id)
const many = (count: number, notes = '') =>
  Array.from({ length: count }, (_, i) => ({
    ...savedRowJson({ id: String(i).padStart(32, '0'), name: `Staging login ${i}`, bytes, what: loginDraft().what }),
    notes
  }))

test('a list too long for one Orca value has no room, and the store stays as it was', async () => {
  const bundle = { kind: 'env_bundle' as const, values: { TOKEN: 'v'.repeat(30_000), OTHER: 'x' } }
  for (const [rows, draft, fields] of [
    [many(199, 'n'.repeat(60)), loginDraft({ name: 'One more' }), { kind: 'login', password: 'pw' }],
    [many(150), envDraft(), bundle]
  ] as const) {
    const r = await startStoreWorker({ secretsInitial: { [INDEX_KEY]: indexJson([...rows]) } })
    current = r
    r.secrets.map.set('draft:0', draftJson(DRAFT_ID, fields, r.clock.now()))
    const before = r.secrets.snapshot()
    const answer = await r.request('credential.save', { id: null, draft, secretsId: DRAFT_ID })
    assert.deepEqual(answer, { ok: false, error: { code: 'too_large', message: NO_ROOM_MESSAGE } })
    assert.deepEqual(r.secrets.snapshot(), before)
    await r.stop()
    current = null
  }
})

test('new workspace names that do not fit leave the list as it was, and it still works', async () => {
  const rows = many(200).map((row) => ({ ...row, workspace: { id: 'ws-local', name: 'x' } }))
  const text = indexJson(rows)
  const r = await startStoreWorker({
    secretsInitial: { [INDEX_KEY]: text }, workspaceList: listOf(ws('ws-local', 'a longer name '.repeat(8)))
  })
  current = r
  await until(() => r.rig.host.calls.some((call) => call.method === 'workspace.list'), Boolean)
  await r.clock.advance(1_000)
  assert.equal((await r.request('credential.list', {}) as { ok: boolean }).ok, true)
  assert.equal(r.secrets.map.get(INDEX_KEY), text)
  assert.equal(r.secrets.calls.filter((call) => call.method === 'set' && call.key === INDEX_KEY).length, 0)
})

test('deleting what is left over takes only what the Snapshot counted', async () => {
  const r = await startStoreWorker({
    secretsInitial: {
      [INDEX_KEY]: indexJson([gone(ID_A, 'Kept', true), gone(ID_B, 'Asked about')]),
      [`credential:${ID_A}`]: secret, [`credential:${ID_B}`]: secret
    },
    workspaceList: listOf(ws('ws-local'))
  })
  current = r
  await until(async () => (await r.rig.worker.request('state.get')).vault!.leftOver, (left) => left[0]?.count === 1)
  assert.deepEqual(await r.request('credential.leftOver', { workspaceId: 'ws-gone', op: 'delete' }), { ok: true, value: null })
  assert.deepEqual(savedIds(r), [ID_A])
  assert.equal(r.secrets.map.get(`credential:${ID_A}`), secret)
  assert.equal(r.secrets.map.get(`credential:${ID_B}`), undefined)
})

test('an empty workspace list, or a workspace back while the delete waits, deletes nothing', async () => {
  const r = await startStoreWorker({
    secretsInitial: { [INDEX_KEY]: indexJson([gone(ID_A, 'A')]), [`credential:${ID_A}`]: secret },
    workspaceList: listOf(ws('ws-local'))
  })
  current = r
  r.rig.host.respond('workspace.list', listOf())
  const empty = await r.request('credential.leftOver', { workspaceId: 'ws-gone', op: 'delete' })
  assert.equal((empty as { error?: { code: string } }).error?.code, 'backend_failed')
  assert.deepEqual(savedIds(r), [ID_A])

  r.rig.host.respond('workspace.list', listOf(ws('ws-local')))
  r.secrets.arm({ at: 1, method: 'get', key: INDEX_KEY, mode: 'hang' })
  const listing = r.request('credential.list', {})
  await until(() => r.secrets.hanging, Boolean)
  const calls = () => r.rig.host.calls.filter((call) => call.method === 'workspace.list').length
  const before = calls()
  const deleting = r.request('credential.leftOver', { workspaceId: 'ws-gone', op: 'delete' })
  await until(calls, (count) => count > before)
  await r.clock.advance(0)
  r.rig.host.respond('workspace.list', listOf(ws('ws-local'), ws('ws-gone')))
  const after = calls()
  const event = r.rig.worker.emit('workspace.created', {
    workspaceId: 'ws-gone', workspaceListId: 'ws-gone', kind: 'worktree', path: '/tmp/ws-gone', branch: 'main'
  })
  await until(calls, (count) => count > after)
  await r.clock.advance(0)
  r.secrets.releaseHang()
  await listing
  await event
  assert.equal((await deleting as { error?: { code: string } }).error?.code, 'invalid_input')
  assert.deepEqual(savedIds(r), [ID_A])
})

test('a stale draft key another page takes during a save keeps the new draft', async () => {
  const r = await startStoreWorker()
  current = r
  await r.clock.advance(DRAFT_STALE_MS + 1_000)
  r.secrets.map.set('draft:0', draftJson(DRAFT_ID, { kind: 'login', password: 'pw' }, r.clock.now()))
  r.secrets.map.set('draft:1', draftJson(OTHER_ID, { kind: 'login', password: 'old' }, 1))
  const fresh = draftJson('e'.repeat(32), { kind: 'login', password: 'new' }, r.clock.now())
  r.secrets.afterCall = (call) => {
    if (call.method === 'set' && call.key === INDEX_KEY) r.secrets.map.set('draft:1', fresh)
  }
  const answer = await r.request('credential.save', { id: null, draft: loginDraft(), secretsId: DRAFT_ID })
  assert.equal((answer as { ok: boolean }).ok, true)
  assert.equal(r.secrets.map.get('draft:0'), undefined)
  assert.equal(r.secrets.map.get('draft:1'), fresh)
})

test('a key that could not be emptied at start keeps a draft a page wrote since', async () => {
  const r = await startStoreWorker({
    secretsInitial: { 'draft:0': draftJson(OTHER_ID, { kind: 'login', password: 'x' }, 1) },
    fault: { at: 1, method: 'delete', mode: 'throw' }
  })
  current = r
  const fresh = draftJson(DRAFT_ID, { kind: 'login', password: 'pw' }, r.clock.now())
  r.secrets.map.set('draft:0', fresh)
  await r.clock.advance(2_000)
  for (let i = 0; i < 50; i++) await new Promise<void>((resolve) => setImmediate(resolve))
  assert.equal(r.secrets.map.get('draft:0'), fresh)
  const answer = await r.request('credential.save', { id: null, draft: loginDraft(), secretsId: DRAFT_ID })
  assert.equal((answer as { ok: boolean }).ok, true)
})

test('a workspace list that never answers ends the save, and the next request goes on', async () => {
  const r = await startStoreWorker()
  current = r
  r.secrets.map.set('draft:0', draftJson(DRAFT_ID, { kind: 'login', password: 'pw' }, r.clock.now()))
  let answerLate: ((value: unknown) => void) | null = null
  r.rig.host.respond('workspace.list', () => new Promise((resolve) => { answerLate = resolve }))
  const saving = r.request('credential.save', {
    id: null, draft: loginDraft({ workspaceId: 'ws-new' }), secretsId: DRAFT_ID
  })
  await until(() => answerLate !== null, Boolean)
  const list = r.request('credential.list', {})
  // The test host passes answers on only when no host call is open, so the store shows who went on.
  const reads = () => r.secrets.calls.filter((call) => call.method === 'get' && call.key === INDEX_KEY).length
  const before = reads()
  await r.clock.advance(3_000)
  const went = await until(reads, (count) => count > before, 300).then(() => true, () => false)
  answerLate!(listOf())
  assert.equal((await saving as { ok: boolean }).ok, false)
  assert.equal((await list as { ok: boolean }).ok, true)
  assert.ok(went, 'the list did not wait for the workspaces')
})

test('a star is refused however it is written', () => {
  for (const host of ['%2A.example.com', '\uff0a.example.com', 'a%2a.example.com']) {
    assert.equal(normalizeHost(host), null, host)
    assert.equal(normalizeOrigin(`https://${host}`), null, host)
  }
})
