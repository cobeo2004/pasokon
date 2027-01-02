// Saving credentials: the steps, merges and refusals that leave the store as it was.

import { afterEach, assert, test } from 'orca/testing'
import { utf8ByteLength, parseIndex } from './index-format.ts'
import { startStoreWorker, type StoreRig } from './store-rig.ts'
import {
  ID_A, DRAFT_ID, apiDraft, draftJson, envDraft, envFields,
  indexJson, loginDraft, loginFields, savedRowJson, secretJson
} from './fixtures.ts'

let current: StoreRig | null = null
afterEach(async () => {
  await current?.stop()
  current = null
})

async function ready(options: Parameters<typeof startStoreWorker>[0] = {}): Promise<StoreRig> {
  current = await startStoreWorker(options)
  return current
}

const storeOf = (r: StoreRig) => r.secrets.snapshot()

test('a new login saves the index, its secret, removes the draft and lists by Credential fields', async () => {
  const r = await ready()
  r.secrets.map.set('draft:0', draftJson(DRAFT_ID, { kind: 'login', password: 'pw' }))
  const answer = await r.request('credential.save', {
    id: null, draft: loginDraft(), secretsId: DRAFT_ID
  }) as { ok: true; value: { id: string } }
  assert.ok(answer.ok, 'save answered ok')
  assert.match(answer.value.id, /^[0-9a-f]{32}$/)
  const id = answer.value.id
  const stored = r.secrets.map
  const index = parseIndex(stored.get('credentials') ?? '')
  assert.ok(index !== null)
  assert.equal(index.rows.length, 1)
  const row = index.rows[0]!
  assert.equal(row.state, 'saved')
  if (row.state !== 'saved') return
  assert.equal(row.id, id)
  assert.equal(row.name, 'Staging')
  assert.equal(row.workspace, null)
  assert.equal(row.kept, false)
  assert.equal(row.pending, null)
  assert.deepEqual(row.what, {
    kind: 'login', allowedOrigins: ['https://example.com'], username: 'person', totp: false
  })
  const secret = secretJson(loginFields('pw'))
  assert.equal(stored.get(`credential:${id}`), secret)
  assert.equal(row.bytes, utf8ByteLength(secret))
  assert.equal(stored.get('draft:0'), undefined)
  const list = await r.request('credential.list', {}) as {
    ok: true; value: { credentials: Record<string, unknown>[] }
  }
  assert.deepEqual(list, {
    ok: true,
    value: {
      credentials: [{
        id,
        name: 'Staging',
        notes: '',
        workspace: null,
        policy: 'ask_per_session',
        lastUsed: null,
        what: {
          kind: 'login', allowedOrigins: ['https://example.com'], username: 'person', totp: false
        }
      }]
    }
  })
  assert.equal('bytes' in list.value.credentials[0]!, false)
  assert.equal('pending' in list.value.credentials[0]!, false)
})

test('a metadata change without a changed secret writes only the index', async () => {
  const fields = loginFields('pw')
  const secret = secretJson(fields)
  const row = savedRowJson({ id: ID_A, what: loginDraft().what, bytes: utf8ByteLength(secret) })
  const r = await ready({
    secretsInitial: {
      credentials: indexJson([row]),
      [`credential:${ID_A}`]: secret
    }
  })
  const before = r.secrets.calls.length
  const answer = await r.request('credential.save', {
    id: ID_A,
    draft: loginDraft({ name: 'Renamed', notes: 'hello' }),
    secretsId: null
  })
  assert.deepEqual(answer, { ok: true, value: { id: ID_A } })
  const calls = r.secrets.calls.slice(before)
  assert.deepEqual(calls.map((call) => call.method), ['get', 'set'])
  assert.equal(calls[1]!.key, 'credentials')
  const index = parseIndex(r.secrets.map.get('credentials') ?? '')!
  const saved = index.rows[0]!
  assert.equal(saved.state, 'saved')
  if (saved.state !== 'saved') return
  assert.equal(saved.name, 'Renamed')
  assert.equal(saved.notes, 'hello')
  assert.equal(saved.pending, null)
  assert.equal(r.secrets.map.get(`credential:${ID_A}`), secret)
})

test('env_bundle merges changed values, removes unlisted settings and refuses a renamed one', async () => {
  const fields = envFields({ OLD: 'one', KEEP: 'two' })
  const secret = secretJson(fields)
  const what = { kind: 'env_bundle' as const, keys: ['OLD', 'KEEP'] }
  const row = savedRowJson({ id: ID_A, name: 'Settings', what, bytes: utf8ByteLength(secret) })
  const r = await ready({
    secretsInitial: {
      credentials: indexJson([row]),
      [`credential:${ID_A}`]: secret
    }
  })
  r.secrets.map.set('draft:0', draftJson(DRAFT_ID, {
    kind: 'env_bundle',
    values: { KEEP: 'changed', RENAMED: 'new' }
  }))
  const removed = await r.request('credential.save', {
    id: ID_A,
    draft: envDraft({ what: { kind: 'env_bundle', keys: ['KEEP'] } }),
    secretsId: null
  })
  assert.deepEqual(removed, { ok: true, value: { id: ID_A } })
  let stored = JSON.parse(r.secrets.map.get(`credential:${ID_A}`) ?? '{}')
  assert.deepEqual(stored.fields, { kind: 'env_bundle', values: { KEEP: 'two' } })

  // A rename needs the new name's value in the draft.
  const renamed = await r.request('credential.save', {
    id: ID_A,
    draft: envDraft({ what: { kind: 'env_bundle', keys: ['RENAMED'] } }),
    secretsId: null
  })
  const renamedAnswer = renamed as { ok: false; error: { code: string } }
  assert.equal(renamedAnswer.ok, false)
  assert.equal(renamedAnswer.error.code, 'invalid_input')

  const typed = await r.request('credential.save', {
    id: ID_A,
    draft: envDraft({ what: { kind: 'env_bundle', keys: ['KEEP', 'RENAMED'] } }),
    secretsId: DRAFT_ID
  })
  assert.deepEqual(typed, { ok: true, value: { id: ID_A } })
  stored = JSON.parse(r.secrets.map.get(`credential:${ID_A}`) ?? '{}')
  assert.deepEqual(stored.fields, {
    kind: 'env_bundle', values: { KEEP: 'changed', RENAMED: 'new' }
  })
})

test('__proto__ and constructor are ordinary setting names, looked up with own keys only', async () => {
  const r = await ready()
  r.secrets.map.set('draft:0', draftJson(DRAFT_ID, {
    kind: 'env_bundle',
    values: {
      ['__proto__']: 'a',
      constructor: 'b',
      toString: 'c'
    }
  }))
  const draft = envDraft({
    what: { kind: 'env_bundle', keys: ['__proto__', 'constructor', 'toString'] }
  })
  const answer = await r.request('credential.save', { id: null, draft, secretsId: DRAFT_ID })
  assert.deepEqual(answer, { ok: true, value: { id: (answer as { ok: true; value: { id: string } }).value.id } }, 'saved')
  const index = parseIndex(r.secrets.map.get('credentials') ?? '')!
  const row = index.rows[0]!
  assert.equal(row.state, 'saved')
  const id = row.id
  const stored = JSON.parse(r.secrets.map.get(`credential:${id}`) ?? '{}')
  assert.deepEqual(stored.fields.values, {
    ['__proto__']: 'a', constructor: 'b', toString: 'c'
  })
})

test('a name clash ignores its own row, is case-insensitive and crosses all workspaces', async () => {
  const fields = loginFields('pw')
  const secret = secretJson(fields)
  const row = savedRowJson({ id: ID_A, name: 'Staging', workspace: { id: 'ws-local', name: 'local' }, what: loginDraft().what, bytes: utf8ByteLength(secret) })
  const r = await ready({
    secretsInitial: {
      credentials: indexJson([row]),
      [`credential:${ID_A}`]: secret,
      'draft:0': draftJson(DRAFT_ID, { kind: 'login', password: 'new' })
    }
  })
  const clash = await r.request('credential.save', {
    id: null,
    draft: loginDraft({ name: 'STAGING' }),
    secretsId: DRAFT_ID
  })
  assert.deepEqual(clash, {
    ok: false,
    error: { code: 'credential_name_taken', message: 'Another credential already has that name.' }
  })
  const own = await r.request('credential.save', {
    id: ID_A,
    draft: loginDraft({ name: 'staging', workspaceId: 'ws-local' }),
    secretsId: null
  })
  assert.deepEqual(own, { ok: true, value: { id: ID_A } })
})

test('api_key merges the key and saves header letters and host form', async () => {
  const r = await ready()
  r.secrets.map.set('draft:0', draftJson(DRAFT_ID, { kind: 'api_key', token: 'pre' }))
  const draft = apiDraft({
    what: {
      kind: 'api_key',
      allowedHosts: ['API.Example.com:443', 'api.example.com'],
      header: 'X-Api-Key',
      scheme: 'Bearer'
    }
  })
  const answer = await r.request('credential.save', { id: null, draft, secretsId: DRAFT_ID })
  assert.equal((answer as { ok: boolean }).ok, true, 'saved')
  const id = (answer as { ok: true; value: { id: string } }).value.id
  const stored = r.secrets.map.get(`credential:${id}`)
  assert.deepEqual(JSON.parse(stored ?? '{}').fields, { kind: 'api_key', token: 'pre' })
  const list = await r.request('credential.list', {}) as { ok: true; value: { credentials: Array<{ what: unknown }> } }
  assert.deepEqual(list.value.credentials[0]!.what, {
    kind: 'api_key',
    allowedHosts: ['api.example.com'],
    header: 'X-Api-Key',
    scheme: 'Bearer'
  })
})

test('every refusal leaves the store byte for byte as it was', async () => {
  const r = await ready({
    secretsInitial: {}
  })
  r.secrets.map.set('draft:0', draftJson(DRAFT_ID, { kind: 'login', password: 'pw' }))
  const before = storeOf(r)
  const bad = [
    { id: null, draft: loginDraft({ name: '' }), secretsId: DRAFT_ID },
    { id: null, draft: loginDraft({ policy: 'auto_allow_workspace' }), secretsId: DRAFT_ID },
    { id: null, draft: loginDraft({ what: { kind: 'login', allowedOrigins: ['ftp://x'], username: 'person', totp: false } }), secretsId: DRAFT_ID },
    { id: null, draft: apiDraft({ what: { kind: 'api_key', allowedHosts: ['api.example.com'], header: 'Host', scheme: 'Bearer' } }), secretsId: DRAFT_ID },
    { id: null, draft: loginDraft(), secretsId: 'e'.repeat(32) }
  ]
  for (const input of bad) {
    const answer = await r.request('credential.save', input)
    assert.equal((answer as { ok: boolean }).ok, false)
    assert.deepEqual(storeOf(r), before)
  }
})
