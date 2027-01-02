// A store that fails or hangs at each step: the answer, a later retry, and nothing lost.

import { afterEach, assert, test } from 'orca/testing'
import { parseIndex, type SavedRow } from './index-format.ts'
import { startStoreWorker, type SecretsCall, type StoreRig } from './store-rig.ts'
import {
  ID_A, ID_B, DRAFT_ID, draftJson, indexJson, loginDraft, loginFields,
  savedRowJson, secretJson
} from './fixtures.ts'

let current: StoreRig | null = null
afterEach(async () => {
  await current?.stop().catch(() => {})
  current = null
})

const bytesOf = (text: string): number => new TextEncoder().encode(text).length
const needsSecrets = {
  ok: false,
  error: {
    code: 'not_supported',
    message: "This needs Orca to keep secrets safely on this Mac, and it can't right now."
  }
}

const rowsOf = (store: Record<string, string>): SavedRow[] => {
  const text = store.credentials
  if (text === undefined) return []
  const index = parseIndex(text)
  assert.ok(index !== null, 'the index parses')
  if (index === null) return []
  for (const row of index.rows) assert.equal(row.state, 'saved', 'no deleting row stays')
  return index.rows.filter((row): row is SavedRow => row.state === 'saved')
}

function settled(store: Record<string, string>): boolean {
  const text = store.credentials
  if (text === undefined) return true
  const index = parseIndex(text)
  if (index === null) return false
  if (index.rows.some((row) => row.state === 'deleting' || row.pending !== null)) return false
  const ids = new Set(index.rows.filter((row) => row.state === 'saved').map((row) => row.id))
  for (const key of Object.keys(store)) {
    if (key.startsWith('credential:') && !ids.has(key.slice('credential:'.length))) return false
  }
  return true
}

type Verdict = 'old' | 'new' | 'other'

type Scenario = {
  initial: Record<string, string>
  setup?: (r: StoreRig) => void
  act: (r: StoreRig) => Promise<unknown>
  verdict: (store: Record<string, string>) => Verdict
}

const oldLogin = loginFields('old-password')
const oldSecret = secretJson(oldLogin)

const scenarios: Record<string, Scenario> = {
  'a new save': {
    initial: {},
    setup: (r) => r.secrets.map.set('draft:0', draftJson(DRAFT_ID, { kind: 'login', password: 'pw' })),
    act: (r) => r.request('credential.save', { id: null, draft: loginDraft(), secretsId: DRAFT_ID }),
    verdict: (store) => {
      const rows = rowsOf(store)
      const ids = Object.keys(store).filter((key) => key.startsWith('credential:'))
      if (rows.length === 0 && ids.length === 0) return 'old'
      if (rows.length !== 1 || ids.length !== 1) return 'other'
      const row = rows[0]!
      if (row.name !== 'Staging' || row.what.kind !== 'login') return 'other'
      const fields = JSON.parse(store[`credential:${row.id}`] ?? '{}').fields
      return fields.password === 'pw' ? 'new' : 'other'
    }
  },
  'a changed save': {
    initial: {
      credentials: indexJson([savedRowJson({ id: ID_A, what: loginDraft().what, bytes: bytesOf(oldSecret) })]),
      [`credential:${ID_A}`]: oldSecret
    },
    setup: (r) => r.secrets.map.set('draft:0', draftJson(DRAFT_ID, { kind: 'login', password: 'new-password' })),
    act: (r) => r.request('credential.save', {
      id: ID_A,
      draft: loginDraft({ what: { kind: 'login', allowedOrigins: ['https://new.example'], username: 'person', totp: false } }),
      secretsId: DRAFT_ID
    }),
    verdict: (store) => {
      const rows = rowsOf(store)
      if (rows.length !== 1) return 'other'
      const row = rows[0]!
      if (row.what.kind !== 'login') return 'other'
      const fields = JSON.parse(store[`credential:${row.id}`] ?? '{}').fields
      const oldAddress = row.what.allowedOrigins[0] === 'https://example.com'
      const newAddress = row.what.allowedOrigins[0] === 'https://new.example'
      if (oldAddress && fields.password === 'old-password') return 'old'
      if (newAddress && fields.password === 'new-password') return 'new'
      return 'other'
    }
  },
  'a delete': {
    initial: {
      credentials: indexJson([savedRowJson({ id: ID_A, what: loginDraft().what, bytes: bytesOf(oldSecret) })]),
      [`credential:${ID_A}`]: oldSecret
    },
    act: (r) => r.request('credential.delete', { id: ID_A }),
    verdict: (store) => {
      const rows = rowsOf(store)
      const keys = Object.keys(store).filter((key) => key.startsWith('credential:'))
      if (rows.length === 1 && keys.length === 1) return 'old'
      if (rows.length === 0 && keys.length === 0) return 'new'
      return 'other'
    }
  },
  'a leftOver delete': {
    initial: {
      credentials: indexJson([
        savedRowJson({ id: ID_A, name: 'A', workspace: { id: 'ws-gone', name: 'Gone' }, what: loginDraft().what, bytes: bytesOf(oldSecret) }),
        savedRowJson({ id: ID_B, name: 'B', workspace: { id: 'ws-gone', name: 'Gone' }, what: loginDraft().what, bytes: bytesOf(oldSecret) })
      ]),
      [`credential:${ID_A}`]: oldSecret,
      [`credential:${ID_B}`]: oldSecret
    },
    act: (r) => r.request('credential.leftOver', { workspaceId: 'ws-gone', op: 'delete' }),
    verdict: (store) => {
      const rows = rowsOf(store)
      const keys = Object.keys(store).filter((key) => key.startsWith('credential:'))
      if (rows.length === 2 && keys.length === 2) return 'old'
      if (rows.length === 0 && keys.length === 0) return 'new'
      return 'other'
    }
  },
  'a leftOver keep': {
    initial: {
      credentials: indexJson([
        savedRowJson({ id: ID_A, name: 'A', workspace: { id: 'ws-gone', name: 'Gone' }, kept: false, what: loginDraft().what, bytes: bytesOf(oldSecret) })
      ]),
      [`credential:${ID_A}`]: oldSecret
    },
    act: (r) => r.request('credential.leftOver', { workspaceId: 'ws-gone', op: 'keep' }),
    verdict: (store) => {
      const rows = rowsOf(store)
      if (rows.length !== 1) return 'other'
      return rows[0]!.kept ? 'new' : 'old'
    }
  }
}

async function waitSettled(r: StoreRig): Promise<void> {
  for (let i = 0; i < 200; i++) {
    if (settled(r.secrets.snapshot())) return
    await new Promise<void>((resolve) => setImmediate(resolve))
  }
  throw new Error('the store never settled')
}

async function trial(
  scenario: Scenario,
  calls: SecretsCall[],
  step: number,
  mode: 'throw' | 'hang',
  land: boolean
): Promise<void> {
  const r = await startStoreWorker({ secretsInitial: { ...scenario.initial } })
  current = r
  try {
    scenario.setup?.(r)
    const fault = mode === 'throw'
      ? { at: step + 1, mode: 'throw' as const }
      : { at: step + 1, mode: 'hang' as const, land }
    r.secrets.arm(fault)
    const pending = scenario.act(r)
    let answer: unknown
    if (mode === 'hang') {
      for (let i = 0; i < 2000 && !r.secrets.hanging; i++) {
        await new Promise<void>((resolve) => setImmediate(resolve))
      }
      assert.ok(r.secrets.hanging, 'the store call hung')
      await r.clock.advance(3_000)
      r.secrets.releaseHang()
      answer = await pending
    } else {
      answer = await pending
    }
    if (mode === 'hang' || calls[step]!.method !== 'protection') await r.clock.advance(1_000)
    await waitSettled(r)
    r.secrets.arm(null)
    const commit = calls.findIndex((call) => call.method === 'set' && call.key === 'credentials')
    assert.ok(commit >= 0, 'the scenario has an index commit')
    const expectedAnswer = step > commit ? { ok: true, value: null, delete: true } : null
    if (expectedAnswer !== null) {
      assert.ok((answer as { ok: boolean }).ok, `${scenario.act.name} step ${step} ${mode}: answered ok`)
    } else {
      assert.deepEqual(answer, needsSecrets, `${scenario.act.name} step ${step} ${mode}`)
    }
    const store = r.secrets.snapshot()
    const verdict = await (async () => {
      const raw = scenario.verdict(store)
      return raw
    })()
    const expectNew = step > commit || (step === commit && mode === 'hang' && land)
    assert.equal(verdict, expectNew ? 'new' : 'old', `${scenario.act.name} step ${step} ${mode} land=${land}`)
    if (!expectNew) {
      scenario.setup?.(r)
      const retried = await scenario.act(r)
      assert.ok((retried as { ok: boolean }).ok, `${scenario.act.name} step ${step} retry answers ok`)
      await waitSettled(r)
      assert.equal(scenario.verdict(r.secrets.snapshot()), 'new', `${scenario.act.name} step ${step} retry`)
    }
  } finally {
    await r.stop().catch(() => {})
    current = null
  }
}

for (const [name, scenario] of Object.entries(scenarios)) {
  test(`fail or hang at each store step of ${name}`, async () => {
    const first = await startStoreWorker({ secretsInitial: { ...scenario.initial } })
    current = first
    try {
      scenario.setup?.(first)
      const base = first.secrets.calls.length
      const ok = await scenario.act(first)
      assert.ok((ok as { ok: boolean }).ok, 'the full run answers ok')
      const calls = first.secrets.calls.slice(base)
      assert.ok(calls.length > 0, 'the run made store calls')
      await first.stop()
      current = null
      for (let step = 0; step < calls.length; step++) {
        await trial(scenario, calls, step, 'throw', false)
        await trial(scenario, calls, step, 'hang', false)
        if (calls[step]!.method === 'set' || calls[step]!.method === 'delete') {
          await trial(scenario, calls, step, 'hang', true)
        }
      }
    } finally {
      await current?.stop().catch(() => {})
      current = null
    }
  })
}
