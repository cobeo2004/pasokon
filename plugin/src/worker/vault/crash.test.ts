// Stop after every single store step: a new worker sees wholly the old or wholly the new state.

import { afterEach, assert, test } from 'orca/testing'
import { parseIndex, serializeIndex, type SavedRow } from './index-format.ts'
import { startStoreWorker, type StoreRig } from './store-rig.ts'
import {
  ID_A, ID_B, DRAFT_ID, draftJson, indexJson, loginDraft, loginFields,
  savedRowJson, secretJson, envDraft, envFields
} from './fixtures.ts'

let current: StoreRig | null = null
afterEach(async () => {
  await current?.stop().catch(() => {})
  current = null
})

const bytesOf = (text: string): number => new TextEncoder().encode(text).length

function consistent(store: Record<string, string>): void {
  const text = store.credentials
  if (text === undefined) return
  const index = parseIndex(text)
  assert.ok(index !== null, 'the index parses')
  if (index === null) return
  const ids = new Set<string>()
  for (const row of index.rows) {
    assert.equal(row.state, 'saved', 'no deleting row stays')
    if (row.state !== 'saved') continue
    assert.equal(row.pending, null, 'no pending secret stays')
    ids.add(row.id)
    assert.ok(store[`credential:${row.id}`] !== undefined, 'a saved row has its secret')
  }
  for (const key of Object.keys(store)) {
    if (!key.startsWith('credential:')) continue
    assert.ok(ids.has(key.slice('credential:'.length)), 'no secret is without a row')
  }
}

const rowFromStore = (store: Record<string, string>): SavedRow | null => {
  const text = store.credentials
  if (text === undefined) return null
  const index = parseIndex(text)
  if (index === null || index.rows.length === 0) return null
  const row = index.rows[0]!
  return row.state === 'saved' ? row : null
}

async function stoppedAt(
  step: number,
  start: () => Promise<StoreRig>,
  act: (r: StoreRig) => Promise<unknown>
): Promise<Record<string, string>> {
  const r = await start()
  const base = r.secrets.calls.length
  let stopping: Promise<void> | null = null
  r.secrets.afterCall = () => {
    if (stopping === null && r.secrets.calls.length - base === step) {
      stopping = r.stop()
    }
  }
  await act(r).catch(() => {})
  if (stopping !== null) await stopping
  return r.secrets.snapshot()
}

async function newWorker(initial: Record<string, string>): Promise<StoreRig> {
  const r = await startStoreWorker({ secretsInitial: initial })
  current = r
  return r
}

async function countSteps(
  initial: Record<string, string>,
  start: () => Promise<StoreRig>,
  act: (r: StoreRig) => Promise<unknown>
): Promise<number> {
  const r = await start()
  const base = r.secrets.calls.length
  await act(r)
  const steps = r.secrets.calls.length - base
  await r.stop()
  return steps
}

test('stop after every store step of a new save leaves old or new, never half', async () => {
  const oldStore: Record<string, string> = {}
  const start = () => startStoreWorker({ secretsInitial: oldStore })
  const steps = await countSteps(
    oldStore,
    start,
    async (r) => {
      r.secrets.map.set('draft:0', draftJson(DRAFT_ID, { kind: 'login', password: 'pw' }))
      await r.request('credential.save', { id: null, draft: loginDraft(), secretsId: DRAFT_ID })
    }
  )
  assert.ok(steps >= 4, `at least four store steps, got ${steps}`)
  for (let step = 1; step <= steps; step++) {
    const run = async (r: StoreRig) => {
      r.secrets.map.set('draft:0', draftJson(DRAFT_ID, { kind: 'login', password: 'pw' }))
      await r.request('credential.save', { id: null, draft: loginDraft(), secretsId: DRAFT_ID })
    }
    const after = await stoppedAt(step, start, run)
    const r = await newWorker(after)
    try {
      const store = r.secrets.snapshot()
      consistent(store)
      const row = rowFromStore(store)
      if (row !== null) {
        assert.equal(row.name, 'Staging')
        assert.deepEqual(row.what, {
          kind: 'login', allowedOrigins: ['https://example.com'], username: 'person', totp: false
        })
        const fields = JSON.parse(store[`credential:${row.id}`] ?? '{}').fields
        assert.deepEqual(fields, { kind: 'login', password: 'pw', totpSecret: null })
      } else {
        assert.equal(Object.keys(store).some((key) => key.startsWith('credential:')), false)
      }
    } finally {
      await r.stop()
      current = null
    }
  }
})

test('stop after every store step of a changed save never leaves old password with new address', async () => {
  const oldFields = loginFields('old-password')
  const oldSecret = secretJson(oldFields)
  const oldWhat = loginDraft().what
  const oldRow = savedRowJson({ id: ID_A, what: oldWhat, bytes: bytesOf(oldSecret) })
  const oldStore: Record<string, string> = {
    credentials: indexJson([oldRow]),
    [`credential:${ID_A}`]: oldSecret
  }
  const run = async (r: StoreRig) => {
    r.secrets.map.set('draft:0', draftJson(DRAFT_ID, { kind: 'login', password: 'new-password' }))
    await r.request('credential.save', {
      id: ID_A,
      draft: loginDraft({ what: { kind: 'login', allowedOrigins: ['https://new.example'], username: 'person', totp: false } }),
      secretsId: DRAFT_ID
    })
  }
  const steps = await countSteps(oldStore, () => startStoreWorker({ secretsInitial: { ...oldStore } }), run)
  assert.ok(steps >= 4, `at least four store steps, got ${steps}`)
  for (let step = 1; step <= steps; step++) {
    const after = await stoppedAt(step, () => startStoreWorker({ secretsInitial: { ...oldStore } }), run)
    const r = await newWorker(after)
    try {
      const store = r.secrets.snapshot()
      consistent(store)
      const row = rowFromStore(store)
      assert.ok(row !== null, 'the row exists')
      if (row === null) continue
      const fields = JSON.parse(store[`credential:${row.id}`] ?? '{}').fields
      const oldOrigin = row.what.kind === 'login' && row.what.allowedOrigins[0] === 'https://example.com'
      const newOrigin = row.what.kind === 'login' && row.what.allowedOrigins[0] === 'https://new.example'
      assert.ok(oldOrigin || newOrigin, 'whole old or new address')
      if (newOrigin) assert.equal(fields.password, 'new-password')
      else assert.equal(fields.password, 'old-password')
    } finally {
      await r.stop()
      current = null
    }
  }
})

test('stop after every store step of a delete and a leftOver delete finishes cleanly', async () => {
  const fields = loginFields('pw')
  const secret = secretJson(fields)
  const row = savedRowJson({ id: ID_A, what: loginDraft().what, bytes: bytesOf(secret) })
  const oldStore: Record<string, string> = {
    credentials: indexJson([row]),
    [`credential:${ID_A}`]: secret
  }
  const deleteSteps = await countSteps(oldStore, () => startStoreWorker({ secretsInitial: { ...oldStore } }), async (r) => {
    await r.request('credential.delete', { id: ID_A })
  })
  assert.ok(deleteSteps >= 3, `delete has at least three steps, got ${deleteSteps}`)
  for (let step = 1; step <= deleteSteps; step++) {
    const after = await stoppedAt(step, () => startStoreWorker({ secretsInitial: { ...oldStore } }), async (r) => {
      await r.request('credential.delete', { id: ID_A })
    })
    const r = await newWorker(after)
    try {
      const store = r.secrets.snapshot()
      consistent(store)
      assert.equal(rowFromStore(store), null, `delete step ${step} is finished`)
      assert.equal(store[`credential:${ID_A}`], undefined)
    } finally {
      await r.stop()
      current = null
    }
  }

  const other = loginFields('pw2')
  const otherSecret = secretJson(other)
  const rowB = savedRowJson({ id: ID_B, name: 'Other', what: loginDraft().what, bytes: bytesOf(otherSecret), workspace: { id: 'ws-gone', name: 'Gone' } })
  const oldGone: Record<string, string> = {
    credentials: indexJson([{ ...row, workspace: { id: 'ws-gone', name: 'Gone' } }, rowB]),
    [`credential:${ID_A}`]: secret,
    [`credential:${ID_B}`]: otherSecret
  }
  const goneSteps = await countSteps(oldGone, () => startStoreWorker({ secretsInitial: { ...oldGone } }), async (r) => {
    await r.request('credential.leftOver', { workspaceId: 'ws-gone', op: 'delete' })
  })
  assert.ok(goneSteps >= 4, `leftOver delete has at least four steps, got ${goneSteps}`)
  for (let step = 1; step <= goneSteps; step++) {
    const after = await stoppedAt(step, () => startStoreWorker({ secretsInitial: { ...oldGone } }), async (r) => {
      await r.request('credential.leftOver', { workspaceId: 'ws-gone', op: 'delete' })
    })
    const r = await newWorker(after)
    try {
      const store = r.secrets.snapshot()
      consistent(store)
      const index = parseIndex(store.credentials ?? '')!
      assert.equal(index.rows.length, 0, `leftOver delete step ${step} finishes all rows`)
    } finally {
      await r.stop()
      current = null
    }
  }
})
