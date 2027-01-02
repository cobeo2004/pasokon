// 200 credentials, 32 KiB of one credential's secrets and 3 MiB in the store, at the edge and one over.

import { afterEach, assert, test } from 'orca/testing'
import { NO_ROOM_MESSAGE, VAULT_LIMITS } from '../../vault-protocol.ts'
import { serializeIndex, type SavedRow } from './index-format.ts'
import { startStoreWorker, type StoreRig } from './store-rig.ts'
import {
  DRAFT_ID, ID_A, draftJson, indexJson, loginDraft, loginFields,
  savedRowJson, secretJson
} from './fixtures.ts'
import { secretFieldsBytes as bytesOfFields, storedSecretBytes as bytesStored } from './secret-fields.ts'

let current: StoreRig | null = null
afterEach(async () => {
  await current?.stop().catch(() => {})
  current = null
})

const textBytes = (text: string): number => new TextEncoder().encode(text).length
const idOf = (index: number): string => index.toString(16).padStart(32, '0')

const manyRows = (count: number): SavedRow[] =>
  Array.from({ length: count }, (_, i) => savedRowJson({
    id: idOf(i + 1),
    name: `C${i}`,
    what: loginDraft().what,
    bytes: 0
  }))

test('200 saved rows refuse a new credential with no room, but an edit still saves', async () => {
  const fields = loginFields('pw')
  const secret = secretJson(fields)
  const rows = manyRows(200)
  rows[0] = savedRowJson({ id: ID_A, name: 'First', what: loginDraft().what, bytes: textBytes(secret) })
  const r = await startStoreWorker({
    secretsInitial: {
      credentials: indexJson(rows),
      [`credential:${ID_A}`]: secret
    }
  })
  current = r
  r.secrets.map.set('draft:0', draftJson(DRAFT_ID, { kind: 'login', password: 'pw' }))
  const full = await r.request('credential.save', { id: null, draft: loginDraft({ name: 'New One' }), secretsId: DRAFT_ID })
  assert.deepEqual(full, {
    ok: false,
    error: { code: 'too_large', message: NO_ROOM_MESSAGE }
  })
  const edit = await r.request('credential.save', {
    id: ID_A,
    draft: loginDraft({ name: 'First Renamed' }),
    secretsId: null
  })
  assert.deepEqual(edit, { ok: true, value: { id: ID_A } })
  await r.stop()
  current = null

  const r2 = await startStoreWorker({ secretsInitial: { credentials: indexJson(manyRows(199)) } })
  current = r2
  r2.secrets.map.set('draft:0', draftJson(DRAFT_ID, { kind: 'login', password: 'pw' }))
  const fits = await r2.request('credential.save', { id: null, draft: loginDraft({ name: 'New One' }), secretsId: DRAFT_ID })
  assert.equal((fits as { ok: boolean }).ok, true)
})

test('32 KiB of secret fields is the edge, and one more byte is too_large', async () => {
  const makeDraft = (length: number) => loginDraft({
    what: { kind: 'login', allowedOrigins: ['https://example.com'], username: '', totp: false }
  })
  const emptyFields = { kind: 'login' as const, password: '', totpSecret: null }
  const base = textBytes(JSON.stringify(emptyFields))
  const edgePassword = 'a'.repeat(VAULT_LIMITS.secretBytes - base)
  const edgeFields = { kind: 'login' as const, password: edgePassword, totpSecret: null }
  assert.equal(bytesOfFields(edgeFields), VAULT_LIMITS.secretBytes)

  const r = await startStoreWorker({ secretsInitial: {} })
  current = r
  r.secrets.map.set('draft:0', draftJson(DRAFT_ID, { kind: 'login', password: edgePassword }))
  const edge = await r.request('credential.save', { id: null, draft: makeDraft(0), secretsId: DRAFT_ID })
  assert.equal((edge as { ok: boolean }).ok, true)
  await r.stop()
  current = null

  const overPassword = edgePassword + 'a'
  const r2 = await startStoreWorker({ secretsInitial: {} })
  current = r2
  r2.secrets.map.set('draft:0', draftJson(DRAFT_ID, { kind: 'login', password: overPassword }))
  const before = r2.secrets.snapshot()
  const over = await r2.request('credential.save', { id: null, draft: makeDraft(1), secretsId: DRAFT_ID })
  assert.deepEqual(over, {
    ok: false,
    error: { code: 'too_large', message: 'That is too large to send.' }
  })
  assert.deepEqual(r2.secrets.snapshot(), before)
})

function totalFor(rows: SavedRow[], next: SavedRow): number {
  const candidate = [...rows, next]
  const text = serializeIndex({ v: 1, rows: candidate })
  return textBytes(text) + candidate.reduce((sum, row) => sum + (row.state === 'saved' ? row.bytes : 0), 0)
}

test('3 MiB in the store counts index text and all bytes, at the edge and one over', async () => {
  const fields = { kind: 'login' as const, password: 'pw', totpSecret: null }
  const what = loginDraft().what
  const bytes = bytesStored(fields)
  const makeNext = (name: string): SavedRow => ({
    state: 'saved', id: '0'.repeat(32), version: 1, bytes, name, notes: '',
    policy: 'ask_per_session', workspace: null, what, lastUsed: null, kept: false, pending: fields
  })
  const makeRow = (x: number): SavedRow =>
    savedRowJson({ id: ID_A, name: 'Existing', what, bytes: x })
  let low = 0
  let high = VAULT_LIMITS.storeBytes
  while (low < high) {
    const mid = Math.floor((low + high + 1) / 2)
    if (totalFor([makeRow(mid)], makeNext('New')) <= VAULT_LIMITS.storeBytes) low = mid
    else high = mid - 1
  }
  const edgeX = low
  const edgeTotal = totalFor([makeRow(edgeX)], makeNext('New'))
  assert.equal(edgeTotal, VAULT_LIMITS.storeBytes)
  assert.equal(totalFor([makeRow(edgeX)], makeNext('Newx')), VAULT_LIMITS.storeBytes + 1)

  const r = await startStoreWorker({
    secretsInitial: { credentials: indexJson([makeRow(edgeX)]) }
  })
  current = r
  r.secrets.map.set('draft:0', draftJson(DRAFT_ID, { kind: 'login', password: 'pw' }))
  const edge = await r.request('credential.save', {
    id: null,
    draft: loginDraft({ name: 'New' }),
    secretsId: DRAFT_ID
  })
  assert.equal((edge as { ok: boolean }).ok, true, 'the edge save fits')
  await r.stop()
  current = null

  const r2 = await startStoreWorker({
    secretsInitial: { credentials: indexJson([makeRow(edgeX)]) }
  })
  current = r2
  r2.secrets.map.set('draft:0', draftJson(DRAFT_ID, { kind: 'login', password: 'pw' }))
  const before = r2.secrets.snapshot()
  const over = await r2.request('credential.save', {
    id: null,
    draft: loginDraft({ name: 'Newx' }),
    secretsId: DRAFT_ID
  })
  assert.deepEqual(over, {
    ok: false,
    error: { code: 'too_large', message: NO_ROOM_MESSAGE }
  })
  assert.deepEqual(r2.secrets.snapshot(), before)
})
