import { assert, test } from 'orca/testing'
import type { OrcaWorkerApi } from 'orca/worker'
import { PAGE_KEY_SECRET } from '../protocol.ts'
import { fakeClock, settle } from '../ui/testing/fake-clock.ts'
import { createPageKey, PAGE_KEY_REQUIRED } from './page-key.ts'

type FakeOptions = {
  protection?: () => Promise<unknown>
  set?: (value: string) => Promise<void>
  get?: () => Promise<string | null>
}

function fakeOrca(options: FakeOptions = {}) {
  const state = {
    order: [] as string[],
    writes: [] as { key: string; value: string }[],
    protections: 0
  }
  const orca = {
    host: {
      call: async (method: string) => {
        state.order.push(method)
        state.protections += 1
        return options.protection ? options.protection() : { status: 'os-keyring' }
      }
    },
    secrets: {
      get: async () => (options.get ? options.get() : (state.writes.at(-1)?.value ?? null)),
      set: async (key: string, value: string) => {
        state.order.push('secrets.set')
        state.writes.push({ key, value })
        if (options.set) await options.set(value)
      },
      delete: async () => {}
    }
  } as unknown as OrcaWorkerApi
  return { orca, state }
}

test('start asks protection, writes a fresh 32-byte hex key, and check tells each state', async () => {
  assert.equal(PAGE_KEY_REQUIRED, true)
  const { orca, state } = fakeOrca()
  const key = createPageKey({ orca, clock: fakeClock() })
  assert.equal(key.check('anything'), 'unavailable')
  await key.start()
  assert.deepEqual(state.order, ['secrets.protection', 'secrets.set'])
  assert.equal(state.writes.length, 1)
  assert.equal(state.writes[0]!.key, PAGE_KEY_SECRET)
  const value = state.writes[0]!.value
  assert.match(value, /^[0-9a-f]{64}$/)
  assert.equal(key.check(value), 'ok')
  assert.equal(key.check(undefined), 'missing')
  assert.equal(key.check(null), 'missing')
  assert.equal(key.check(''), 'wrong')
  assert.equal(key.check(3), 'wrong')
  assert.equal(key.check(true), 'wrong')
  assert.equal(key.check({ pageKey: value }), 'wrong')
  assert.equal(key.check(value.slice(0, 63)), 'wrong')
  assert.equal(key.check('0'.repeat(64)), 'wrong')
})

test('a new key is made at each start and the old one is no longer accepted', async () => {
  const { orca, state } = fakeOrca()
  const key = createPageKey({ orca, clock: fakeClock() })
  await key.start()
  const first = state.writes.at(-1)!.value
  await key.start()
  const second = state.writes.at(-1)!.value
  assert.equal(state.writes.length, 2)
  assert.match(second, /^[0-9a-f]{64}$/)
  assert.notEqual(first, second)
  assert.equal(key.check(first), 'wrong')
  assert.equal(key.check(second), 'ok')
})

test('an unprotected, refused or unanswered protection asks no write and stays unavailable', async () => {
  for (const protection of [
    async () => ({ status: 'unavailable' }),
    async () => Promise.reject(new Error('denied')),
    async () => ({ status: 'something-else' })
  ]) {
    const { orca, state } = fakeOrca({ protection })
    const key = createPageKey({ orca, clock: fakeClock() })
    await key.start()
    assert.equal(state.writes.length, 0)
    assert.equal(key.check(undefined), 'unavailable')
    assert.equal(key.check('anything'), 'unavailable')
  }
})

test('a slow protection gives up after 3 seconds and requests wait at most 3 seconds', async () => {
  const clock = fakeClock(1000)
  const { orca, state } = fakeOrca({ protection: () => new Promise(() => {}) })
  const key = createPageKey({ orca, clock })
  let started = false
  let waited = false
  const starting = key.start().then(() => { started = true })
  const waiting = key.wait().then(() => { waited = true })
  await clock.advance(2_999)
  assert.equal(started, false)
  assert.equal(waited, false)
  assert.equal(key.check('anything'), 'unavailable')
  await clock.advance(1)
  await starting
  await waiting
  assert.equal(started, true)
  assert.equal(waited, true)
  assert.equal(state.writes.length, 0)
  assert.equal(key.check('anything'), 'unavailable')
})

test('a slow write counts unavailable after 3 seconds and its late answer does not make it ready', async () => {
  const clock = fakeClock(1000)
  let release: () => void = () => {}
  const { orca, state } = fakeOrca({
    set: () => new Promise<void>((resolve) => { release = resolve })
  })
  const key = createPageKey({ orca, clock })
  const starting = key.start()
  let waited = false
  const waiting = key.wait().then(() => { waited = true })
  await clock.advance(2_999)
  assert.equal(waited, false)
  assert.equal(state.writes.length, 1)
  await clock.advance(1)
  await starting
  await waiting
  assert.equal(waited, true)
  const value = state.writes[0]!.value
  assert.equal(key.check(value), 'unavailable')
  release()
  await settle()
  assert.equal(key.check(value), 'unavailable')
})

test('a failed write is tried again after 1 s, 5 s and then every 30 s, until the store works', async () => {
  const clock = fakeClock(1000)
  let refuse = true
  const { orca, state } = fakeOrca({
    set: async () => {
      if (refuse) throw new Error('vault refused')
    }
  })
  const key = createPageKey({ orca, clock })
  await key.start()
  assert.equal(state.writes.length, 1)
  assert.equal(key.check(state.writes[0]!.value), 'unavailable')
  await clock.advance(999)
  assert.equal(state.writes.length, 1)
  await clock.advance(1)
  assert.equal(state.writes.length, 2)
  await clock.advance(4_999)
  assert.equal(state.writes.length, 2)
  await clock.advance(1)
  assert.equal(state.writes.length, 3)
  await clock.advance(60_000)
  assert.equal(state.writes.length, 5)
  assert.equal(key.check(state.writes[0]!.value), 'unavailable')

  refuse = false
  await clock.advance(30_000)
  assert.equal(state.writes.length, 6)
  assert.equal(key.check(state.writes[0]!.value), 'ok')
  await clock.advance(600_000)
  assert.equal(state.writes.length, 6)
})

test('a retry that succeeds makes the same start usable', async () => {
  const clock = fakeClock(0)
  let attempts = 0
  const { orca, state } = fakeOrca({
    set: async () => {
      attempts += 1
      if (attempts === 1) throw new Error('temporary')
    }
  })
  const key = createPageKey({ orca, clock })
  await key.start()
  const value = state.writes[0]!.value
  assert.equal(key.check(value), 'unavailable')
  await clock.advance(1_000)
  assert.equal(state.writes.length, 2)
  assert.equal(state.writes[1]!.value, value)
  assert.equal(key.check(value), 'ok')
})

test('a failed write whose error holds the key surfaces no error', async () => {
  const { orca, state } = fakeOrca({
    set: async (value) => {
      throw new Error(`failed ${value}`)
    }
  })
  const key = createPageKey({ orca, clock: fakeClock() })
  await key.start()
  const value = state.writes[0]!.value
  assert.match(value, /^[0-9a-f]{64}$/)
  assert.equal(key.check(value), 'unavailable')
})

test('a newer start ignores an older slow protection and stop cancels retries', async () => {
  const clock = fakeClock(0)
  let release: (value: unknown) => void = () => {}
  let asks = 0
  const { orca, state } = fakeOrca({
    protection: () => {
      asks += 1
      if (asks === 1) return new Promise((resolve) => { release = resolve })
      return Promise.resolve({ status: 'os-keyring' })
    }
  })
  const key = createPageKey({ orca, clock })
  const first = key.start()
  await clock.advance(0)
  const second = key.start()
  await second
  await first
  const value = state.writes.at(-1)!.value
  release({ status: 'os-keyring' })
  await settle()
  assert.equal(state.writes.length, 1)
  assert.equal(key.check(value), 'ok')
  key.stop()
  assert.equal(key.check(value), 'unavailable')
})

test('a protection question that failed or took too long is asked again, an unprotected store is not', async () => {
  for (const first of [async () => Promise.reject(new Error('busy')), () => new Promise(() => {})]) {
    const clock = fakeClock(0)
    let asks = 0
    const { orca, state } = fakeOrca({
      protection: () => (++asks === 1 ? first() : Promise.resolve({ status: 'os-keyring' }))
    })
    const key = createPageKey({ orca, clock })
    void key.start()
    await clock.advance(3_999)
    await clock.advance(1)
    assert.equal(asks, 2)
    assert.equal(key.check(state.writes[0]!.value), 'ok')
  }
  const clock = fakeClock(0)
  const { orca, state } = fakeOrca({ protection: async () => ({ status: 'unavailable' }) })
  await createPageKey({ orca, clock }).start()
  await clock.advance(600_000)
  assert.equal(state.protections, 1)
})

test('held tells a key a page can read from a slow and a failing store, and puts a lost one back', async () => {
  const clock = fakeClock(0)
  let get: () => Promise<string | null> = async () => null
  const { orca, state } = fakeOrca({ get: () => get() })
  const key = createPageKey({ orca, clock })
  await key.start()
  const value = state.writes[0]!.value
  get = async () => value
  assert.equal(await key.held(), 'held')
  assert.equal(state.writes.length, 1)
  get = async () => null
  assert.equal(await key.held(), 'held')
  assert.deepEqual(state.writes.map((write) => write.value === value), [true, true])
  get = async () => { throw new Error('vault refused') }
  assert.equal(await key.held(), 'failed')
  get = () => new Promise(() => {})
  let answer: string | null = null
  void key.held().then((held) => { answer = held })
  await clock.advance(999)
  assert.equal(answer, null)
  await clock.advance(1)
  assert.equal(answer, 'slow')
})

test('a store that never answers counts as failing once a page would have given up, and as well when it answers', async () => {
  const clock = fakeClock(0)
  let get: () => Promise<string | null> = () => new Promise(() => {})
  const { orca, state } = fakeOrca({ get: () => get() })
  const key = createPageKey({ orca, clock })
  await key.start()
  const look = async () => {
    const answer = key.held()
    await clock.advance(1_000)
    return answer
  }
  assert.equal(await look(), 'slow')
  await clock.advance(1_000)
  assert.equal(await look(), 'failed')
  get = async () => state.writes[0]!.value
  assert.equal(await look(), 'held')
  get = () => new Promise(() => {})
  assert.equal(await look(), 'slow')
})
