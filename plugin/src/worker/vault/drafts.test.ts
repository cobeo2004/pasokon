// Draft keys: emptied at start, matched, refused, stale ones deleted, and another page's draft kept.

import { afterEach, assert, test } from 'orca/testing'
import { DRAFT_STALE_MS } from '../../vault-protocol.ts'
import { parseIndex } from './index-format.ts'
import { startStoreWorker, type StoreRig } from './store-rig.ts'
import {
  DRAFT_ID, ID_A, ID_B, OTHER_ID, draftJson, indexJson, loginDraft,
  loginFields, savedRowJson, secretJson
} from './fixtures.ts'

let current: StoreRig | null = null
afterEach(async () => {
  await current?.stop().catch(() => {})
  current = null
})

async function ready(options: Parameters<typeof startStoreWorker>[0] = {}): Promise<StoreRig> {
  current = await startStoreWorker(options)
  return current
}

const bytesOf = (text: string): number => new TextEncoder().encode(text).length

test('start empties all eight draft keys and finishes pending and deleting rows before ok', async () => {
  const oldSecret = secretJson(loginFields('old'))
  const newFields = loginFields('new')
  const pendingRow = savedRowJson({
    id: ID_A, name: 'Staging', what: loginDraft().what,
    bytes: bytesOf(secretJson(newFields)), pending: newFields
  })
  const deleting = { state: 'deleting' as const, id: ID_B }
  const r = await ready({
    secretsInitial: {
      credentials: indexJson([pendingRow, deleting]),
      [`credential:${ID_A}`]: oldSecret,
      [`credential:${ID_B}`]: oldSecret,
      'draft:0': draftJson(OTHER_ID, { kind: 'login', password: 'x' }),
      'draft:1': '{',
      'draft:2': 'x',
      'draft:3': 'y',
      'draft:4': 'z',
      'draft:5': 'a',
      'draft:6': 'b',
      'draft:7': 'c'
    }
  })
  for (let i = 0; i < 8; i++) assert.equal(r.secrets.map.get(`draft:${i}`), undefined, `draft:${i}`)
  assert.equal(r.secrets.map.get(`credential:${ID_A}`), secretJson(newFields))
  assert.equal(r.secrets.map.get(`credential:${ID_B}`), undefined)
  const index = parseIndex(r.secrets.map.get('credentials') ?? '')!
  assert.equal(index.rows.length, 1)
  assert.equal(index.rows[0]!.state, 'saved')
  if (index.rows[0]!.state !== 'saved') return
  assert.equal(index.rows[0]!.pending, null)
  assert.equal(r.secrets.calls.filter((call) => call.method === 'delete' && call.key?.startsWith('draft:')).length, 8)
})

test('a missing, broken, wrong-shaped or unknown draft is draft_gone or invalid_input', async () => {
  const r = await ready()
  const before = r.secrets.snapshot()
  const none = await r.request('credential.save', {
    id: null, draft: loginDraft(), secretsId: DRAFT_ID
  })
  assert.deepEqual(none, {
    ok: false,
    error: { code: 'draft_gone', message: 'Try again in a moment.' }
  })
  assert.deepEqual(r.secrets.snapshot(), before)

  r.secrets.map.set('draft:0', '{')
  const broken = await r.request('credential.save', {
    id: null, draft: loginDraft(), secretsId: DRAFT_ID
  })
  assert.deepEqual(broken, {
    ok: false,
    error: { code: 'draft_gone', message: 'Try again in a moment.' }
  })
  r.secrets.map.set('draft:0', JSON.stringify({
    v: 1, id: DRAFT_ID, at: 1, fields: { kind: 'login', password: 5 }
  }))
  const wrongShape = await r.request('credential.save', {
    id: null, draft: loginDraft(), secretsId: DRAFT_ID
  })
  assert.equal((wrongShape as { ok: boolean }).ok, false)
  assert.equal((wrongShape as { error: { code: string } }).error.code, 'draft_gone')

  const noId = await r.request('credential.save', { id: null, draft: loginDraft(), secretsId: null })
  assert.equal((noId as { ok: boolean }).ok, false)
  assert.equal((noId as { error: { code: string } }).error.code, 'invalid_input')
})

test('a draft whose fields kind differs from what kind is refused and left alone', async () => {
  const secret = secretJson(loginFields('pw'))
  const row = savedRowJson({ id: ID_A, what: loginDraft().what, bytes: bytesOf(secret) })
  const r = await ready({
    secretsInitial: {
      credentials: indexJson([row]),
      [`credential:${ID_A}`]: secret
    }
  })
  const draft = draftJson(DRAFT_ID, { kind: 'api_key', token: 't' })
  r.secrets.map.set('draft:0', draft)
  const before = r.secrets.snapshot()
  const answer = await r.request('credential.save', {
    id: ID_A, draft: loginDraft(), secretsId: DRAFT_ID
  })
  assert.equal((answer as { ok: boolean }).ok, false)
  const failure = answer as { ok: false; error: { code: string; message: string } }
  assert.equal(failure.error.code, 'invalid_input')
  assert.ok(failure.error.message.includes('fields.kind'))
  assert.deepEqual(r.secrets.snapshot(), before)
})

test('stale drafts of another id are deleted after a save, fresh and exact-age ones stay', async () => {
  const r = await ready()
  const now = r.clock.now()
  r.secrets.map.set('draft:0', draftJson(DRAFT_ID, { kind: 'login', password: 'pw' }, now))
  r.secrets.map.set('draft:1', draftJson(OTHER_ID, { kind: 'login', password: 'old' }, now - DRAFT_STALE_MS - 1))
  r.secrets.map.set('draft:2', draftJson(OTHER_ID, { kind: 'login', password: 'edge' }, now - DRAFT_STALE_MS))
  r.secrets.map.set('draft:3', draftJson(OTHER_ID, { kind: 'login', password: 'fresh' }, now))
  r.secrets.map.set('draft:4', '{')
  const answer = await r.request('credential.save', {
    id: null, draft: loginDraft(), secretsId: DRAFT_ID
  })
  assert.equal((answer as { ok: boolean }).ok, true)
  assert.equal(r.secrets.map.get('draft:0'), undefined)
  assert.equal(r.secrets.map.get('draft:1'), undefined)
  assert.ok(r.secrets.map.get('draft:2') !== undefined, 'exactly DRAFT_STALE_MS old stays')
  assert.ok(r.secrets.map.get('draft:3') !== undefined, 'fresh stays')
  assert.equal(r.secrets.map.get('draft:4'), '{', 'broken draft is untouched')
})

test('another page takes the matched key after the commit: its draft is not deleted', async () => {
  const r = await ready()
  r.secrets.map.set('draft:0', draftJson(DRAFT_ID, { kind: 'login', password: 'pw' }))
  let overwritten = false
  r.secrets.afterCall = (call) => {
    if (overwritten) return
    if (call.method === 'set' && call.key === 'credentials') {
      overwritten = true
      r.secrets.map.set('draft:0', draftJson(OTHER_ID, { kind: 'login', password: 'other' }))
    }
  }
  const answer = await r.request('credential.save', {
    id: null, draft: loginDraft(), secretsId: DRAFT_ID
  })
  assert.equal((answer as { ok: boolean }).ok, true)
  assert.ok(overwritten, 'the key was taken after the commit')
  const currentDraft = JSON.parse(r.secrets.map.get('draft:0') ?? '{}')
  assert.equal(currentDraft.id, OTHER_ID)
})

test('a draft key that cannot be emptied at start does not stop it, and is tried again after 1 s', async () => {
  const fields = loginFields('new')
  const oldSecret = secretJson(loginFields('old'))
  const pendingRow = savedRowJson({
    id: ID_A, what: loginDraft().what, bytes: bytesOf(secretJson(fields)), pending: fields
  })
  const r = await ready({
    secretsInitial: {
      credentials: indexJson([pendingRow]),
      [`credential:${ID_A}`]: oldSecret,
      'draft:0': draftJson(OTHER_ID, { kind: 'login', password: 'x' })
    },
    fault: { at: 1, method: 'delete', mode: 'throw' }
  })
  const list = await r.request('credential.list', {}) as { ok: boolean }
  assert.equal(list.ok, true, 'the start went on')
  assert.equal(r.secrets.map.get('credential:' + ID_A), secretJson(fields))
  assert.ok(r.secrets.map.get('draft:0') !== undefined, 'the failed key is still there')
  const deletes = () => r.secrets.calls.filter((call) => call.method === 'delete' && call.key === 'draft:0').length
  const before = deletes()
  await r.clock.advance(999)
  assert.equal(deletes(), before)
  await r.clock.advance(1)
  for (let i = 0; i < 100 && r.secrets.map.get('draft:0') !== undefined; i++) {
    await new Promise<void>((resolve) => setImmediate(resolve))
  }
  assert.equal(r.secrets.map.get('draft:0'), undefined)
})
