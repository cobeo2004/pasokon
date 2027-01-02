import { assert, test } from 'orca/testing'
import { settle } from '../../ui/testing/fake-clock.ts'
import type { Client, ClientAnswer } from '../daemon/client.ts'
import { daemonSnapshot, remoteSpace } from '../testing/wire.ts'
import type { TokenStore } from './store.ts'
import { createRemoteTokens } from './tokens.ts'

type Put = { path: string; body: unknown; answer: (value: ClientAnswer) => void }

function fakeClient() {
  const puts: Put[] = []
  const client = {
    ready: () => true,
    port: () => 1,
    get: async () => ({ ok: true, body: {} }),
    post: async () => ({ ok: true, body: {} }),
    put: (path: string, body: unknown) =>
      new Promise<ClientAnswer>((resolve) => puts.push({ path, body, answer: resolve }))
  } as unknown as Client
  return { client, puts }
}

function fakeStore(
  options: {
    tokens?: Record<string, string>
    get?: (id: string) => Promise<string | null>
    keep?: (ids: ReadonlySet<string>, alive?: () => boolean) => Promise<void>
  } = {}
) {
  const gets: string[] = []
  const keeps: { ids: string[]; alive?: () => boolean }[] = []
  const store = {
    protected: async () => true,
    get: async (id: string) => {
      gets.push(id)
      return options.get ? options.get(id) : (options.tokens?.[id] ?? null)
    },
    save: async () => {},
    keep: async (ids: ReadonlySet<string>, alive?: () => boolean) => {
      keeps.push({ ids: [...ids].sort(), alive })
      if (options.keep) await options.keep(ids, alive)
    }
  } as TokenStore
  return { store, gets, keeps }
}

test('stop leaves nothing sent or written, even from work already started', async () => {
  const { client, puts } = fakeClient()
  const writes: string[][] = []
  let release: (token: string | null) => void = () => {}
  const store: TokenStore = {
    protected: async () => true,
    get: () => new Promise((resolve) => { release = resolve }),
    save: async () => {},
    keep: async (ids, alive) => {
      await Promise.resolve()
      if (!alive || alive()) writes.push([...ids].sort())
    }
  }
  const tokens = createRemoteTokens({ client, store })
  tokens.ready()
  tokens.snapshot(daemonSnapshot({ spaces: [remoteSpace('far-1')] }))
  tokens.stop()
  release('TOKEN')
  await settle()
  tokens.snapshot(daemonSnapshot({ spaces: [remoteSpace('far-2')] }))
  await settle()
  assert.deepEqual(puts, [])
  assert.deepEqual(writes, [])
})

test('an answer from an older run changes nothing in the new run', async () => {
  const { client, puts } = fakeClient()
  const { store } = fakeStore({ tokens: { 'far-1': 'old' } })
  const tokens = createRemoteTokens({ client, store })
  const wire = daemonSnapshot({ spaces: [remoteSpace('far-1')] })
  tokens.ready()
  tokens.snapshot(wire)
  await settle()
  assert.equal(puts.length, 1)
  assert.equal(puts[0]!.path, '/spaces/far-1/token')
  assert.deepEqual(puts[0]!.body, { token: 'old' })

  tokens.ready()
  puts[0]!.answer({ ok: true, body: {} })
  await settle()
  tokens.snapshot(wire)
  await settle()
  assert.equal(puts.length, 2, 'the old run did not count this id as sent')
  assert.deepEqual(puts[1]!.body, { token: 'old' })
  puts[1]!.answer({ ok: true, body: {} })
  await settle()
})

test('a create holds back null, and its id counts as sent and fresh', async () => {
  const { client, puts } = fakeClient()
  const { store, keeps } = fakeStore()
  const tokens = createRemoteTokens({ client, store })
  tokens.ready()
  let finish: (value: { spaceId: string } | null) => void = () => {}
  const creating = tokens.create(
    () => new Promise<{ spaceId: string } | null>((resolve) => { finish = resolve })
  )
  tokens.snapshot(daemonSnapshot({ spaces: [remoteSpace('far-new')] }))
  await settle()
  assert.equal(puts.length, 0, 'no null while a create is in progress')

  finish({ spaceId: 'far-new' })
  await creating
  await settle()
  assert.equal(puts.length, 0)
  assert.ok(keeps.at(-1)?.ids.includes('far-new'))
})

test('the end of a failed create looks again and sends null for a missing token', async () => {
  const { client, puts } = fakeClient()
  const { store } = fakeStore()
  const tokens = createRemoteTokens({ client, store })
  tokens.ready()
  let finish: (value: { spaceId: string } | null) => void = () => {}
  const creating = tokens.create(
    () => new Promise<{ spaceId: string } | null>((resolve) => { finish = resolve })
  )
  tokens.snapshot(daemonSnapshot({ spaces: [remoteSpace('far-old')] }))
  await settle()
  assert.equal(puts.length, 0, 'no null while a create is in progress')

  finish(null)
  await creating
  await settle()
  assert.equal(puts.length, 1)
  assert.equal(puts[0]!.path, '/spaces/far-old/token')
  assert.deepEqual(puts[0]!.body, { token: null })
})
