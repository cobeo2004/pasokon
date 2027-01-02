// The six credential requests, their input edges, starting and unavailable, and the Snapshot's rev.

import { afterEach, assert, test } from 'orca/testing'
import type { Snapshot } from '../../protocol.ts'
import { errorText } from '../../ui/core/result.ts'
import { startStoreWorker, type StoreRig } from '../vault/store-rig.ts'
import {
  DRAFT_ID, ID_A, ID_B, draftJson, indexJson, loginDraft, loginFields,
  savedRowJson, secretJson
} from '../vault/fixtures.ts'

let current: StoreRig | null = null
afterEach(async () => {
  await current?.stop().catch(() => {})
  current = null
})

const bytesOf = (text: string): number => new TextEncoder().encode(text).length
const secret = secretJson(loginFields('pw'))
const row = (id: string, name: string, workspace: { id: string; name: string } | null = null) =>
  savedRowJson({ id, name, workspace, bytes: bytesOf(secret), what: loginDraft().what })
const INVALID = { code: 'invalid_input', message: errorText('invalid_input') }
const NEEDS = {
  ok: false,
  error: {
    code: 'not_supported',
    message: "This needs Orca to keep secrets safely on this Mac, and it can't right now."
  }
}
const NOT_READY = { ok: false, error: { code: 'not_ready', message: errorText('not_ready') } }
const APPROVAL_ENDED = { ok: false, error: { code: 'approval_ended', message: errorText('approval_ended') } }
const APPROVAL = 'a'.repeat(32)

const isInvalid = (answer: unknown): boolean => {
  if (typeof answer !== 'object' || answer === null) return false
  const value = answer as { ok?: unknown; error?: { code?: unknown; message?: unknown } }
  return value.ok === false && value.error?.code === 'invalid_input' &&
    typeof value.error.message === 'string' && value.error.message.length > 0
}

test('the requests answer not_ready while the vault is starting', async () => {
  const r = await startStoreWorker({
    waitVault: false,
    fault: { at: 1, method: 'get', key: 'credentials', mode: 'hang' }
  })
  current = r
  for (let i = 0; i < 100 && r.key() === null; i++) {
    await new Promise<void>((resolve) => setImmediate(resolve))
  }
  const pending = [
    r.request('credential.list', {}),
    r.request('credential.save', { id: null, draft: loginDraft(), secretsId: DRAFT_ID }),
    r.request('credential.delete', { id: ID_A }),
    r.request('credential.leftOver', { workspaceId: 'ws', op: 'keep' }),
    r.request('credential.answer', { approvalId: APPROVAL, answer: 'once' }),
    r.request('credential.revoke')
  ]
  await new Promise<void>((resolve) => setImmediate(resolve))
  await new Promise<void>((resolve) => setImmediate(resolve))
  r.secrets.releaseHang()
  const answers = await Promise.all(pending)
  assert.deepEqual(answers, [
    NOT_READY, NOT_READY, NOT_READY, NOT_READY, APPROVAL_ENDED, { ok: true, value: null }
  ])
})

test('an unavailable vault answers not_supported for list, save, delete and leftOver', async () => {
  const r = await startStoreWorker({ secretsInitial: { credentials: '{' } })
  current = r
  assert.equal((await r.rig.worker.request('state.get')).vault?.state, 'unavailable')
  const before = r.secrets.snapshot()
  assert.deepEqual(await r.request('credential.list', {}), NEEDS)
  assert.deepEqual(await r.request('credential.save', {
    id: null, draft: loginDraft(), secretsId: DRAFT_ID
  }), NEEDS)
  assert.deepEqual(await r.request('credential.delete', { id: ID_A }), NEEDS)
  assert.deepEqual(await r.request('credential.leftOver', { workspaceId: 'ws-gone', op: 'keep' }), NEEDS)
  assert.deepEqual(await r.request('credential.answer', { approvalId: APPROVAL, answer: 'deny' }), APPROVAL_ENDED)
  assert.deepEqual(await r.request('credential.revoke'), { ok: true, value: null })
  assert.deepEqual(r.secrets.snapshot(), before)
  await r.stop()
  current = null

  const r2 = await startStoreWorker({ protectionStatus: 'unavailable' })
  current = r2
  assert.deepEqual(await r2.request('credential.list', {}), NEEDS)
  assert.deepEqual(await r2.request('credential.save', {
    id: null, draft: loginDraft(), secretsId: DRAFT_ID
  }), NEEDS)
  assert.deepEqual(await r2.request('credential.delete', { id: ID_A }), NEEDS)
  assert.deepEqual(await r2.request('credential.leftOver', { workspaceId: 'ws', op: 'delete' }), NEEDS)
  assert.deepEqual(await r2.request('credential.revoke'), { ok: true, value: null })
})

test('inputs take exact keys, valid ids and enums, and refusals never repeat a value', async () => {
  const r = await startStoreWorker({ secretsInitial: { credentials: indexJson([row(ID_A, 'A')]) } })
  current = r
  const marker = 'INPUT-MARKER-77'
  const bad: [string, unknown][] = [
    ['credential.list', { extra: marker }],
    ['credential.save', { id: null, draft: loginDraft(), secretsId: DRAFT_ID, extra: marker }],
    ['credential.save', { id: 'bad', draft: loginDraft(), secretsId: null }],
    ['credential.save', { id: 'A'.repeat(32), draft: loginDraft(), secretsId: null }],
    ['credential.save', { id: null, draft: loginDraft(), secretsId: 'bad' }],
    ['credential.save', { id: null, draft: loginDraft(), secretsId: 'C'.repeat(32) }],
    ['credential.delete', { id: 'c1' }],
    ['credential.delete', { id: 'A'.repeat(32) }],
    ['credential.delete', { id: ID_A, extra: marker }],
    ['credential.answer', { approvalId: 'a1', answer: 'once' }],
    ['credential.answer', { approvalId: 'A'.repeat(32), answer: 'once' }],
    ['credential.answer', { approvalId: APPROVAL, answer: 'maybe' }],
    ['credential.answer', { approvalId: APPROVAL, answer: 'once', extra: marker }],
    ['credential.leftOver', { workspaceId: '', op: 'keep' }],
    ['credential.leftOver', { workspaceId: 'ws', op: 'drop' }],
    ['credential.leftOver', { workspaceId: 'ws', op: 'keep', extra: marker }]
  ]
  for (const [name, input] of bad) {
    const answer = await r.request(name, input)
    assert.ok(isInvalid(answer), `${name} ${JSON.stringify(input)} -> ${JSON.stringify(answer)}`)
    assert.ok(
      JSON.stringify(answer).includes(marker) === false,
      `${name} repeated the sent value`
    )
  }
  for (const answer of ['once', 'session', 'deny'] as const) {
    assert.deepEqual(
      await r.request('credential.answer', { approvalId: APPROVAL, answer }),
      APPROVAL_ENDED
    )
  }
})

test('list returns saved credentials by field only, sorted by name without case then id', async () => {
  const idC = 'c'.repeat(32)
  const idD = 'd'.repeat(32)
  const idE = 'e'.repeat(32)
  const rows = [
    row(idC, 'Beta'),
    row(ID_B, 'Alpha'),
    row(ID_A, 'alpha'),
    { state: 'deleting' as const, id: idE },
    savedRowJson({
      id: idD, name: 'Pending', what: loginDraft().what, bytes: 80,
      pending: loginFields('SECRET-MARKER')
    })
  ]
  const r = await startStoreWorker({ secretsInitial: { credentials: indexJson(rows) } })
  current = r
  const answer = await r.request('credential.list', {}) as {
    ok: true; value: { credentials: Array<Record<string, unknown>> }
  }
  assert.deepEqual(answer.value.credentials.map((item) => item.name), ['alpha', 'Alpha', 'Beta', 'Pending'])
  assert.deepEqual(answer.value.credentials.map((item) => item.id), [ID_A, ID_B, idC, idD])
  for (const item of answer.value.credentials) {
    assert.deepEqual(Object.keys(item).sort(), ['id', 'lastUsed', 'name', 'notes', 'policy', 'what', 'workspace'])
  }
  assert.equal(JSON.stringify(answer).includes('SECRET-MARKER'), false)
})


test('a store failure during a request answers not_supported, and a later retry loses nothing', async () => {
  const fields = loginFields('pw')
  const storedSecret = secretJson(fields)
  const r = await startStoreWorker({
    secretsInitial: {
      ...{
        credentials: indexJson([
          row(ID_A, 'Gone A', { id: 'ws-gone', name: 'Gone' }),
          row(ID_B, 'Gone B', { id: 'ws-gone', name: 'Gone' })
        ]),
        [`credential:${ID_A}`]: storedSecret,
        [`credential:${ID_B}`]: storedSecret
      }
    }
  })
  current = r
  r.secrets.arm({ at: 1, method: 'get', key: 'credentials', mode: 'throw' })
  assert.deepEqual(await r.request('credential.list', {}), NEEDS)
  r.secrets.arm(null)
  assert.equal(((await r.request('credential.list', {})) as { ok: boolean }).ok, true)

  const draft = draftJson(DRAFT_ID, { kind: 'login', password: 'pw' })
  r.secrets.map.set('draft:0', draft)
  const beforeSave = r.secrets.snapshot()
  r.secrets.arm({ at: 1, method: 'set', key: 'credentials', mode: 'throw' })
  assert.deepEqual(await r.request('credential.save', {
    id: null, draft: loginDraft({ name: 'New' }), secretsId: DRAFT_ID
  }), NEEDS)
  assert.equal(r.secrets.map.get('draft:0'), draft, 'a refused save leaves the draft')
  assert.deepEqual(r.secrets.snapshot(), beforeSave)
  r.secrets.arm(null)
  const saved = await r.request('credential.save', {
    id: null, draft: loginDraft({ name: 'New' }), secretsId: DRAFT_ID
  }) as { ok: true; value: { id: string } }
  assert.equal(saved.ok, true)
  const newId = saved.value.id

  r.secrets.arm({ at: 1, method: 'set', key: 'credentials', mode: 'throw' })
  assert.deepEqual(await r.request('credential.delete', { id: newId }), NEEDS)
  r.secrets.arm(null)
  assert.deepEqual(await r.request('credential.delete', { id: newId }), { ok: true, value: null })

  r.secrets.arm({ at: 1, method: 'set', key: 'credentials', mode: 'throw' })
  assert.deepEqual(await r.request('credential.leftOver', { workspaceId: 'ws-gone', op: 'delete' }), NEEDS)
  r.secrets.arm(null)
  assert.deepEqual(await r.request('credential.leftOver', { workspaceId: 'ws-gone', op: 'delete' }), { ok: true, value: null })
  const index = JSON.parse(r.secrets.map.get('credentials') ?? '{}')
  assert.equal(index.rows.length, 0)
})

test('a save moves vault.rev once, at the publisher usual gap', async () => {
  const r = await startStoreWorker({})
  current = r
  await r.rig.worker.request('state.get')
  await r.clock.advance(1_000)
  r.secrets.map.set('draft:0', draftJson(DRAFT_ID, { kind: 'login', password: 'pw' }))
  const first = await r.request('credential.save', {
    id: null, draft: loginDraft(), secretsId: DRAFT_ID
  }) as { ok: true; value: { id: string } }
  assert.equal(first.ok, true)
  await r.rig.worker.request('state.get')
  const before = await r.rig.worker.request('state.get')
  const postsBefore = r.rig.worker.posts.filter((post) => post.event === 'state.changed').length
  r.secrets.map.set('draft:0', draftJson(DRAFT_ID, { kind: 'login', password: 'new' }))
  const saved = await r.request('credential.save', {
    id: first.value.id,
    draft: loginDraft({ name: 'Renamed' }),
    secretsId: DRAFT_ID
  })
  assert.equal((saved as { ok: boolean }).ok, true)
  assert.equal(
    r.rig.worker.posts.filter((post) => post.event === 'state.changed').length,
    postsBefore,
    'no post before the usual gap'
  )
  await r.clock.advance(499)
  assert.equal(r.rig.worker.posts.filter((post) => post.event === 'state.changed').length, postsBefore)
  await r.clock.advance(1)
  const posts = r.rig.worker.posts.filter((post) => post.event === 'state.changed')
  assert.equal(posts.length, postsBefore + 1)
  const snapshot = posts.at(-1)!.payload as Snapshot
  assert.equal(snapshot.vault!.rev, before.vault!.rev + 1)
  const after = await r.rig.worker.request('state.get')
  assert.equal(after.vault!.rev, before.vault!.rev + 1)
  await r.clock.advance(1_000)
  assert.equal(r.rig.worker.posts.filter((post) => post.event === 'state.changed').length, postsBefore + 1)
})
