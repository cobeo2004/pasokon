// What the page does with orca.secrets for saved logins and keys: Show reads one saved field, and a
// save leaves its changed secrets in one of the eight drafts. Every value here is made up.

import { assert, test } from 'orca/testing'
import { DRAFT_SECRETS, DRAFT_STALE_MS, type DraftFields, type SecretFields, type StoredDraft } from '../../../protocol.ts'
import { settle } from '../../testing/fake-clock.ts'
import { vaultStore } from '../../testing/vault-store.ts'
import { createVaultSecrets } from './vault-secrets.ts'

const NOW = 1_800_000_000_000
const FIELDS: DraftFields = { kind: 'api_key', token: 'made-up-token' }
const otherId = (n: number) => String(n).padStart(32, 'f')
const draftText = (over: object = {}) => JSON.stringify({ v: 1, id: otherId(1), at: NOW, fields: FIELDS, ...over })

function setUp() {
  const store = vaultStore()
  let filled = 0
  const random = (bytes: Uint8Array) => void bytes.fill(++filled)
  return { store, vault: createVaultSecrets(store, () => NOW, random) }
}

const password = (fields: SecretFields) => (fields.kind === 'login' ? fields.password : null)
const login = (over: object = {}) =>
  JSON.stringify({ v: 1, fields: { kind: 'login', password: 'made-up-password', totpSecret: null, ...over } })

test('reveal reads that one credential and answers only what is picked', async () => {
  const { store, vault } = setUp()
  store.kept.set('credential:c1', login())
  assert.ok((await vault.reveal('c1', password)) === 'made-up-password')
  assert.deepEqual(store.log, ['read credential:c1'])
})

test('reveal answers null for anything that is not there to show', async () => {
  const cases: [string, string | null, (fields: SecretFields) => unknown][] = [
    ['absent', null, password],
    ['not JSON', 'not json made-up-password', password],
    ['another version', JSON.stringify({ v: 2, fields: { kind: 'login', password: 'made-up-password' } }), password],
    ['no fields', JSON.stringify({ v: 1 }), password],
    ['another kind', JSON.stringify({ v: 1, fields: { kind: 'api_key', token: 'made-up-token' } }), password],
    ['a missing field', login({ password: undefined }), password],
    ['not a string', login({ password: 7 }), password],
    ['a pick that cannot be made', login(), (fields) => (fields as unknown as { values: Record<string, string> }).values.API_URL]
  ]
  for (const [what, text, pick] of cases) {
    const { store, vault } = setUp()
    if (text !== null) store.kept.set('credential:c1', text)
    assert.equal((await vault.reveal('c1', pick)) === null, true, what)
  }
})

test('reveal rejects when the store does', async () => {
  const { store, vault } = setUp()
  store.fail('read')
  await assert.rejects(vault.reveal('c1', password))
})

test('a draft goes into the first key, with its own id and the time, and is read back', async () => {
  const { store, vault } = setUp()
  const id = await vault.putDraft(FIELDS)
  assert.equal(id, '01'.repeat(16))
  const draft = JSON.parse(store.kept.get('draft:0')!) as StoredDraft
  assert.deepEqual([draft.v, draft.id, draft.at, Object.keys(draft.fields).join()], [1, id, NOW, 'kind,token'])
  assert.ok((draft.fields as { token: string }).token === 'made-up-token')
  assert.deepEqual(store.log, [...DRAFT_SECRETS.map((key) => `read ${key}`), 'write draft:0', 'read draft:0'])
})

test('the eight keys are read at the same time', async () => {
  const { store, vault } = setUp()
  store.holdReads()
  const put = vault.putDraft(FIELDS)
  await Promise.resolve()
  assert.equal(store.log.length, 8)
  store.releaseReads()
  assert.equal(typeof (await put), 'string')
})

test('a key is free when empty, stale, from the future or holding nothing that is a draft', async () => {
  const cases: [string, string, boolean][] = [
    ['in use', draftText(), false],
    ['as old as may be', draftText({ at: NOW - DRAFT_STALE_MS }), false],
    ['as far ahead as may be', draftText({ at: NOW + DRAFT_STALE_MS }), false],
    ['stale', draftText({ at: NOW - DRAFT_STALE_MS - 1 }), true],
    ['from the future', draftText({ at: NOW + DRAFT_STALE_MS + 1 }), true],
    ['not JSON', 'nothing made up', true],
    ['not an object', '7', true],
    ['another version', draftText({ v: 2 }), true],
    ['no id', draftText({ id: undefined }), true],
    ['no time', draftText({ at: 'now' }), true],
    ['no fields', draftText({ fields: undefined }), true]
  ]
  for (const [what, first, free] of cases) {
    const { store, vault } = setUp()
    store.kept.set('draft:0', first)
    await vault.putDraft(FIELDS)
    assert.equal(store.log.includes('write draft:0'), free, what)
    assert.equal(store.log.includes('write draft:1'), !free, what)
  }
})

test('all eight in use: no room, and nothing is written', async () => {
  const { store, vault } = setUp()
  DRAFT_SECRETS.forEach((key, i) => store.kept.set(key, draftText({ id: otherId(i) })))
  assert.equal(await vault.putDraft(FIELDS), null)
  assert.equal(store.log.filter((line) => line.startsWith('write')).length, 0)
})

test('lost to another window once: it starts over and takes the next free key', async () => {
  const { store, vault } = setUp()
  store.afterWrite(1, (key) => store.kept.set(key, draftText()))
  const id = await vault.putDraft(FIELDS)
  assert.equal(typeof id, 'string')
  assert.equal((JSON.parse(store.kept.get('draft:1')!) as StoredDraft).id, id)
  assert.equal((JSON.parse(store.kept.get('draft:0')!) as StoredDraft).id, otherId(1))
})

test('lost to another window twice: no room', async () => {
  const { store, vault } = setUp()
  store.afterWrite(2, (key) => store.kept.set(key, draftText()))
  assert.equal(await vault.putDraft(FIELDS), null)
  assert.equal(store.log.filter((line) => line.startsWith('write')).length, 2)
})

test('a store that fails rejects the draft, and what was written is taken out again', async () => {
  for (const what of ['read', 'write'] as const) {
    const { store, vault } = setUp()
    store.fail(what)
    await assert.rejects(vault.putDraft(FIELDS))
  }
  // Written, and then it cannot be read back once.
  const { store, vault } = setUp()
  store.afterWrite(1, () => store.fail('read', 1))
  await assert.rejects(vault.putDraft(FIELDS))
  await new Promise((resolve) => setTimeout(resolve, 0))
  assert.equal(store.kept.size, 0)
})

test('dropping a draft deletes it only from the key that still holds its id', async () => {
  const { store, vault } = setUp()
  store.kept.set('draft:0', draftText({ id: otherId(1) }))
  store.kept.set('draft:3', draftText({ id: otherId(2) }))
  await vault.dropDraft(otherId(2))
  assert.deepEqual([...store.kept.keys()], ['draft:0'])
  assert.deepEqual(store.log.filter((line) => line.startsWith('delete')), ['delete draft:3'])
  await vault.dropDraft(otherId(9))
  assert.deepEqual([...store.kept.keys()], ['draft:0'])
})

test('dropping a draft never throws', async () => {
  for (const what of ['read', 'delete'] as const) {
    const { store, vault } = setUp()
    store.kept.set('draft:0', draftText())
    store.fail(what)
    await vault.dropDraft(otherId(1))
  }
})

test('a write that lands after it was given up is taken out again', async () => {
  const store = vaultStore()
  let land = () => {}
  const writeSecret = (key: string, text: string, late?: () => void) => {
    land = () => (store.kept.set(key, text), late?.())
    return Promise.reject(new Error('given up'))
  }
  const vault = createVaultSecrets({ ...store, writeSecret }, () => NOW, (bytes) => void bytes.fill(7))
  await assert.rejects(vault.putDraft({ kind: 'api_key', token: 'made-up-key' }))
  await settle()
  land()
  await settle()
  assert.equal(store.kept.size, 0)
})
