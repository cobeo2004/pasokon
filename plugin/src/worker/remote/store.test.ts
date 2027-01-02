import { assert, test } from 'orca/testing'
import type { OrcaWorkerApi } from 'orca/worker'
import { fakeClock, settle } from '../../ui/testing/fake-clock.ts'
import { createTokenStore, parseTokens, REMOTE_TOKENS_KEY } from './store.ts'

type FakeOptions = {
  secret?: string
  protection?: () => Promise<unknown>
  get?: () => Promise<string | null>
  set?: (value: string) => Promise<void>
  remove?: () => Promise<void>
}

function fakeOrca(options: FakeOptions = {}) {
  const state = {
    text: options.secret ?? null,
    gets: 0,
    writes: [] as { key: string; value: string }[],
    deletes: [] as string[]
  }
  const orca = {
    host: {
      call: async () => (options.protection ? options.protection() : { status: 'os-keyring' })
    },
    secrets: {
      get: async () => {
        state.gets += 1
        return options.get ? options.get() : state.text
      },
      set: async (key: string, value: string) => {
        state.writes.push({ key, value })
        if (options.set) await options.set(value)
        state.text = value
      },
      delete: async (key: string) => {
        state.deletes.push(key)
        if (options.remove) await options.remove()
        state.text = null
      }
    }
  } as unknown as OrcaWorkerApi
  return { orca, state }
}

test('round trips tokens through the one remoteTokens secret', async () => {
  const { orca, state } = fakeOrca()
  const store = createTokenStore(orca, fakeClock())
  assert.equal(await store.protected(), true)
  assert.equal(await store.get('a'), null)
  await store.save('a', 'one')
  assert.deepEqual(state.writes, [{ key: REMOTE_TOKENS_KEY, value: JSON.stringify({ a: 'one' }) }])
  assert.equal(await store.get('a'), 'one')
  await store.save('b', 'two')
  assert.deepEqual(parseTokens(await state.text), { a: 'one', b: 'two' })
  assert.equal(await store.get('b'), 'two')
})

test('secret text that is not an object of strings counts as empty', async () => {
  for (const secret of ['not json', '[]', 'null', '"text"', '{"a":1}', '{"a":null}']) {
    const { orca } = fakeOrca({ secret })
    const store = createTokenStore(orca, fakeClock())
    assert.equal(await store.get('a'), null, secret)
  }
  const { orca, state } = fakeOrca({ secret: '{broken' })
  const store = createTokenStore(orca, fakeClock())
  await store.save('a', 'one')
  assert.deepEqual(parseTokens(state.text), { a: 'one' })
})

test('two saves at once keep both ids', async () => {
  const { orca, state } = fakeOrca()
  const store = createTokenStore(orca, fakeClock())
  await Promise.all([store.save('a', 'one'), store.save('b', 'two')])
  assert.deepEqual(parseTokens(state.text), { a: 'one', b: 'two' })
})

test('keep removes other ids, writes only on change and deletes the empty secret', async () => {
  const { orca, state } = fakeOrca()
  const store = createTokenStore(orca, fakeClock())
  await store.save('a', 'one')
  await store.save('b', 'two')
  await store.save('c', 'three')
  const writes = state.writes.length
  await store.keep(new Set(['a', 'c']))
  assert.deepEqual(parseTokens(state.text), { a: 'one', c: 'three' })
  assert.equal(state.writes.length, writes + 1)
  await store.keep(new Set(['a', 'c']))
  assert.equal(state.writes.length, writes + 1, 'nothing changed, so nothing is written')
  await store.keep(new Set())
  assert.equal(state.text, null)
  assert.deepEqual(state.deletes, [REMOTE_TOKENS_KEY])
  await store.keep(new Set())
  assert.deepEqual(state.deletes, [REMOTE_TOKENS_KEY], 'an absent secret is already empty')
  assert.equal(await store.get('a'), null)
})

test('protection is true only for os-keyring, and any error or other status is false', async () => {
  assert.equal(await createTokenStore(fakeOrca().orca, fakeClock()).protected(), true)
  const unavailable = fakeOrca({ protection: async () => ({ status: 'unavailable' }) })
  assert.equal(await createTokenStore(unavailable.orca, fakeClock()).protected(), false)
  const thrown = fakeOrca({ protection: async () => Promise.reject(new Error('denied')) })
  assert.equal(await createTokenStore(thrown.orca, fakeClock()).protected(), false)
})

test('get and save reject when Orca refuses, and no error text holds a token', async () => {
  const token = 'TOKEN-IN-ERROR-MARKER'
  const readBlocked = fakeOrca({ get: async () => Promise.reject(new Error(token)) })
  const blocked = createTokenStore(readBlocked.orca, fakeClock())
  await assert.rejects(blocked.get('a'))
  await assert.rejects(blocked.save('a', token), (error: unknown) => !(error as Error).message.includes(token))

  const writeBlocked = fakeOrca({ set: async () => Promise.reject(new Error(token)) })
  const write = createTokenStore(writeBlocked.orca, fakeClock())
  await assert.rejects(write.save('a', token), (error: unknown) => !(error as Error).message.includes(token))

  const deleteBlocked = fakeOrca({ secret: JSON.stringify({ a: token }), remove: async () => Promise.reject(new Error(token)) })
  const remove = createTokenStore(deleteBlocked.orca, fakeClock())
  await assert.rejects(remove.keep(new Set()), (error: unknown) => !(error as Error).message.includes(token))
})

test('protected, get and save each give up after 3 seconds through the clock', async () => {
  const never = (): Promise<never> => new Promise(() => {})

  const protectionClock = fakeClock(1000)
  const protection = createTokenStore(fakeOrca({ protection: never }).orca, protectionClock)
  let protectionDone = false
  const protectedPromise = protection.protected().then((value) => {
    protectionDone = true
    return value
  })
  await protectionClock.advance(2_999)
  assert.equal(protectionDone, false)
  await protectionClock.advance(1)
  assert.equal(await protectedPromise, false)

  const getClock = fakeClock(1000)
  const getter = createTokenStore(fakeOrca({ get: never }).orca, getClock)
  const getPromise = assert.rejects(getter.get('a'))
  await getClock.advance(2_999)
  assert.equal(getClock.pending(), 1)
  await getClock.advance(1)
  await getPromise

  const saveClock = fakeClock(1000)
  let release: (value: string | null) => void = () => {}
  const { orca, state } = fakeOrca({
    get: () => new Promise<string | null>((resolve) => { release = resolve })
  })
  const saver = createTokenStore(orca, saveClock)
  const savePromise = assert.rejects(saver.save('a', 'TOKEN-TIMED-OUT'))
  await saveClock.advance(3_000)
  await savePromise
  release(null)
  await settle()
  assert.deepEqual(state.writes, [], 'a save that gave up does not write later')
})
