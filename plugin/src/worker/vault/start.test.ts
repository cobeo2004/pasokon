// Start: unreadable indexes, an unavailable store, retries and stop.

import { afterEach, assert, test } from 'orca/testing'
import { until } from '../testing/rig.ts'
import { parseIndex } from './index-format.ts'
import { startStoreWorker, type StoreRig } from './store-rig.ts'
import { DRAFT_ID, ID_A, draftJson, loginDraft, savedRowJson } from './fixtures.ts'

let current: StoreRig | null = null
afterEach(async () => {
  await current?.stop().catch(() => {})
  current = null
})

test('an index that does not understand is unavailable for good and nothing is written over it', async () => {
  const good = savedRowJson({ id: ID_A, what: loginDraft().what })
  const broken = [
    '{',
    '[]',
    JSON.stringify({ v: 2, rows: [] }),
    JSON.stringify({ v: 1, rows: [good, { state: 'saved', id: ID_A }] }),
    JSON.stringify({ v: 1, rows: [{ ...good, version: 0 }] }),
    JSON.stringify({ v: 1, rows: [good, { ...good, name: 'Other' }] })
  ]
  for (const credentials of broken) {
    const draft = draftJson(DRAFT_ID, { kind: 'login', password: 'pw' })
    const r = await startStoreWorker({
      secretsInitial: { credentials, 'draft:0': draft }
    })
    current = r
    const snapshot = await r.rig.worker.request('state.get')
    assert.equal(snapshot.vault?.state, 'unavailable', credentials)
    assert.deepEqual(snapshot.vault?.leftOver, [])
    assert.equal(r.secrets.map.get('credentials'), credentials)
    assert.equal(r.secrets.map.get('draft:0'), draft)
    const reads = r.secrets.calls.filter(
      (call) => call.method === 'get' && call.key === 'credentials'
    ).length
    assert.equal(reads, 1)
    assert.equal(
      r.secrets.calls.some((call) =>
        call.method === 'delete' ||
        (call.method === 'set' && call.key !== 'pageKey')
      ),
      false,
      'nothing was written over the broken index'
    )
    await r.clock.advance(60_000)
    assert.equal(
      r.secrets.calls.filter((call) => call.method === 'get' && call.key === 'credentials').length,
      1,
      'a broken index is not tried again'
    )
    assert.equal(r.secrets.map.get('credentials'), credentials)
    await r.stop()
    current = null
  }
})

test('protection that is not os-keyring makes the vault unavailable for good', async () => {
  const r = await startStoreWorker({ protectionStatus: 'unavailable' })
  current = r
  const snapshot = await r.rig.worker.request('state.get')
  assert.equal(snapshot.vault?.state, 'unavailable')
  const protections = r.secrets.calls.filter((call) => call.method === 'protection').length
  assert.equal(r.secrets.calls.some((call) => call.method === 'get' || call.method === 'delete'), false)
  await r.clock.advance(60_000)
  assert.equal(r.secrets.calls.filter((call) => call.method === 'protection').length, protections)
  assert.equal((await r.rig.worker.request('state.get')).vault?.state, 'unavailable')
})

test('a failed index read is retried after 1, 5, 30, 30 s, and a good retry starts the vault', async () => {
  const draft = draftJson(DRAFT_ID, { kind: 'login', password: 'pw' })
  const r = await startStoreWorker({
    secretsInitial: { 'draft:0': draft },
    fault: { at: 1, method: 'get', key: 'credentials', mode: 'throw' }
  })
  current = r
  const reads = () => r.secrets.calls.filter(
    (call) => call.method === 'get' && call.key === 'credentials'
  ).length
  const state = async () => (await r.rig.worker.request('state.get')).vault?.state
  assert.equal(await state(), 'unavailable')
  assert.equal(reads(), 1)
  assert.equal(r.secrets.map.get('draft:0'), draft, 'drafts wait for a good read')

  for (const delay of [1_000, 5_000, 30_000]) {
    r.secrets.arm({ at: 1, method: 'get', key: 'credentials', mode: 'throw' })
    const before = reads()
    await r.clock.advance(delay - 1)
    await new Promise<void>((resolve) => setImmediate(resolve))
    assert.equal(reads(), before, `nothing after ${delay - 1} ms`)
    await r.clock.advance(1)
    await until(reads, (count) => count >= before + 1)
    await new Promise<void>((resolve) => setImmediate(resolve))
    assert.equal(await state(), 'unavailable')
  }
  r.secrets.arm({ at: 1, method: 'get', key: 'credentials', mode: 'throw' })
  const before = reads()
  await r.clock.advance(29_999)
  assert.equal(reads(), before)
  await r.clock.advance(1)
  await until(reads, (count) => count >= before + 1)
  await new Promise<void>((resolve) => setImmediate(resolve))
  assert.equal(await state(), 'unavailable')

  r.secrets.arm(null)
  const last = reads()
  await r.clock.advance(30_000)
  await until(reads, (count) => count >= last + 1)
  await until(state, (value) => value === 'ok')
  assert.equal(await state(), 'ok')
  assert.equal(r.secrets.map.get('draft:0'), undefined)
})

test('stop leaves no timer and no write after it', async () => {
  const r = await startStoreWorker({
    secretsInitial: { 'draft:0': draftJson(DRAFT_ID, { kind: 'login', password: 'pw' }) },
    fault: { at: 1, method: 'delete', mode: 'throw' }
  })
  assert.equal((await r.rig.worker.request('state.get')).vault?.state, 'ok')
  const calls = r.secrets.calls.length
  const before = r.secrets.snapshot()
  await r.stop()
  current = null
  await r.clock.advance(120_000)
  assert.equal(r.secrets.calls.length, calls, 'no store call after stop')
  assert.deepEqual(r.secrets.snapshot(), before)
  assert.equal(r.clock.pending(), 0)
})

test('a timed-out index write that landed refreshes the view once on reload', async () => {
  const r = await startStoreWorker({})
  current = r
  await r.rig.worker.request('state.get')
  const before = await r.rig.worker.request('state.get')
  const beforeRev = before.vault!.rev
  r.secrets.map.set('draft:0', draftJson(DRAFT_ID, { kind: 'login', password: 'pw' }))
  r.secrets.arm({ at: 1, method: 'set', key: 'credentials', mode: 'hang', land: true })
  const pending = r.request('credential.save', {
    id: null, draft: loginDraft(), secretsId: DRAFT_ID
  })
  for (let i = 0; i < 2000 && !r.secrets.hanging; i++) {
    await new Promise<void>((resolve) => setImmediate(resolve))
  }
  assert.equal(r.secrets.hanging, true, 'the commit call hangs after it landed')
  await r.clock.advance(3_000)
  r.secrets.releaseHang()
  const answer = await pending as { ok: boolean; error: { code: string } }
  assert.equal(answer.ok, false)
  assert.equal(answer.error.code, 'not_supported')
  assert.equal((await r.rig.worker.request('state.get')).vault!.rev, beforeRev)

  await r.clock.advance(1_000)
  await until(
    () => parseIndex(r.secrets.map.get('credentials') ?? '')?.rows[0],
    (row) => row !== undefined && row.state === 'saved' && row.pending === null
  )
  const after = await r.rig.worker.request('state.get')
  assert.equal(after.vault!.rev, beforeRev + 1)
  const list = await r.request('credential.list', {}) as {
    ok: true; value: { credentials: Array<{ name: string }> }
  }
  assert.deepEqual(list.value.credentials.map((item) => item.name), ['Staging'])
})
