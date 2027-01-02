// The requests only a person may make carry the page key, and no other does. No assertion here prints
// a key: a sent key is shown by its label.

import type { PluginRequests } from 'orca'
import { assert, test } from 'orca/testing'
import { PAGE_KEY_SECRET } from '../../../protocol.ts'
import { done, errorText, fail } from '../../core/result.ts'
import { fakeClock, settle } from '../../testing/fake-clock.ts'
import { createBridge } from './bridge.ts'
import { createPageKeyRequest, type KeyedRequest } from './page-key.ts'

const FIRST = 'first-page-key'
const SECOND = 'second-page-key'
const REFUSED = fail('not_from_page', errorText('not_from_page'))

// A Record, so the type check fails until a request added to the contract is listed on one side.
const KEYED: Record<KeyedRequest, object> = {
  'lease.take': { spaceId: 'app' },
  'lease.handBack': { spaceId: 'app', epoch: 1, note: '' },
  'viewer.open': { spaceId: 'app', profile: 'panel', codecs: ['jpeg'], takeOver: true },
  'external.prepare': { spaceId: 'app' },
  'clipboard.send': { spaceId: 'app' },
  'clipboard.fetch': { spaceId: 'app' },
  'space.run': { spaceId: 'app', op: 'delete' },
  'orphan.run': { runtimeId: 'r1', op: 'delete' },
  'space.create': { name: 'n', workspaceId: null, source: { kind: 'docker' } },
  'space.logs': { spaceId: 'app' },
  'project.output': { spaceId: 'app' },
  'project.run': { spaceId: 'app', op: 'stop', workspaceId: null },
  'project.port': { spaceId: 'app', port: null },
  'credential.list': {},
  'credential.save': { id: null, draft: {}, secretsId: null },
  'credential.delete': { id: 'c1' },
  'credential.answer': { approvalId: 'a1', answer: 'deny' },
  'credential.leftOver': { workspaceId: 'ws', op: 'keep' }
}
const OTHERS: Record<Exclude<keyof PluginRequests, KeyedRequest | `fixture.${string}`>, object | undefined> = {
  'state.get': undefined,
  'setup.recheck': undefined,
  'setup.run': { check: 'image' },
  'setup.copyCommand': { check: 'sidecar' },
  'viewer.setProfile': { viewerId: 'v1', profile: 'tab' },
  'viewer.heartbeat': { viewerId: null, lastSeq: 0, needKey: false },
  'viewer.close': { viewerId: 'v1' },
  'viewer.input': { viewerId: 'v1', epoch: 1, events: [] },
  'tab.open': { spaceId: 'app' },
  'teleport.apps': { spaceId: 'app' },
  'teleport.plan': { spaceId: 'app', appId: 'a' },
  'teleport.run': { spaceId: 'app', planId: 'p', include: [] },
  'credential.revoke': undefined
}

const label = (key: unknown) =>
  key === FIRST ? 'first' : key === SECOND ? 'second' : key === '' ? 'empty' : key === null ? 'null' : typeof key

type Read = () => Promise<string | null>

/** A page's request over a worker that asks a guarded request for `asks`, and a store read by `read`. */
function rig({ read, asks = FIRST, secrets = true }: { read?: Read; asks?: string; secrets?: boolean } = {}) {
  const clock = fakeClock(1000)
  const it: { asks: string; read: Read; reads: number } = { asks, read: read ?? (async () => it.asks), reads: 0 }
  const sent: { name: string; input: any; options: unknown; at: number }[] = []
  const orca = {
    plugin: {
      request(name: string, input: any, options: unknown) {
        sent.push({ name, input, options, at: clock.now() - 1000 })
        const guarded = Object.hasOwn(KEYED, name)
        return Promise.resolve(guarded && input?.pageKey !== it.asks ? REFUSED : done(null))
      }
    },
    ...(secrets && {
      secrets: {
        get(key: string) {
          assert.equal(key, PAGE_KEY_SECRET)
          it.reads++
          return it.read()
        }
      }
    })
  }
  const request = createPageKeyRequest(createBridge(orca as never, clock.setTimer))
  const ask = (name: string, input?: object) => request(name as 'lease.take', input as never) as Promise<unknown>
  /** Every request sent, its key shown by its label. */
  const keys = () => sent.map(({ name, input }) => [name, input && 'pageKey' in input ? label(input.pageKey) : 'none'])
  const later = <T>(ms: number, value: T) => new Promise<T>((resolve) => clock.setTimer(() => resolve(value), ms))
  return { it, clock, sent, keys, ask, later }
}

test('each request only a person may make carries the key, and no other request does', async () => {
  const r = rig()
  await settle()
  for (const [name, input] of Object.entries(KEYED)) {
    assert.deepEqual(await r.ask(name, input), done(null), name)
  }
  assert.deepEqual(r.keys(), Object.keys(KEYED).map((name) => [name, 'first']))
  r.sent.length = 0
  for (const [name, input] of Object.entries(OTHERS)) await r.ask(name, input)
  assert.deepEqual(r.keys(), Object.keys(OTHERS).map((name) => [name, 'none']))
  Object.values(OTHERS).forEach((input, i) => assert.ok(r.sent[i]!.input === input, 'sent as it was given'))
})

test('the key is read once, when the surface is made', async () => {
  const r = rig()
  await settle()
  assert.equal(r.it.reads, 1)
  await r.ask('lease.take', KEYED['lease.take'])
  await r.ask('clipboard.send', KEYED['clipboard.send'])
  assert.equal(r.it.reads, 1)
})

test('a key that changed is read again and the request repeated once, with one answer', async () => {
  const r = rig()
  await settle()
  r.it.asks = SECOND
  assert.deepEqual(await r.ask('lease.take', KEYED['lease.take']), done(null))
  assert.deepEqual(r.keys(), [['lease.take', 'first'], ['lease.take', 'second']])
  assert.equal(r.it.reads, 2)
  await r.ask('clipboard.send', KEYED['clipboard.send'])
  assert.deepEqual(r.keys().at(-1), ['clipboard.send', 'second'], 'the new key is kept')
})

test('refused twice, the refusal goes to the caller: two requests, never three', async () => {
  const r = rig({ read: async () => FIRST, asks: SECOND })
  await settle()
  assert.deepEqual(await r.ask('lease.handBack', KEYED['lease.handBack']), REFUSED)
  assert.deepEqual(r.keys(), [['lease.handBack', 'first'], ['lease.handBack', 'first']])
  assert.equal(r.it.reads, 2)
})

test('only a refusal of the key is repeated', async () => {
  const r = rig()
  await settle()
  const answers = [fail('stale_lease', 'Moved.'), fail('not_supported', 'No.'), done(null)]
  const seen: unknown[] = []
  const request = createPageKeyRequest({
    request: (async () => answers[seen.length]) as never,
    readPageKey: async () => FIRST
  })
  for (const answer of answers) {
    seen.push(await request('project.port', { spaceId: 'app', port: null } as never))
    assert.deepEqual(seen.at(-1), answer)
  }
  assert.equal(seen.length, 3)
})

test('a request that throws is not repeated', async () => {
  let calls = 0
  const request = createPageKeyRequest({
    request: (async () => {
      calls++
      throw Object.assign(new Error('slow down'), { code: 'rate_limited' })
    }) as never,
    readPageKey: async () => FIRST
  })
  await assert.rejects(() => request('lease.take', { spaceId: 'app' }), /slow down/)
  assert.equal(calls, 1)
})

test('two requests refused at the same moment share one read', async () => {
  const r = rig()
  await settle()
  r.it.asks = SECOND
  r.it.read = () => r.later(100, SECOND)
  const take = r.ask('lease.take', KEYED['lease.take'])
  const open = r.ask('viewer.open', KEYED['viewer.open'])
  await r.clock.advance(100)
  assert.deepEqual([await take, await open], [done(null), done(null)])
  assert.equal(r.it.reads, 2, 'one at the start and one for both refusals')
  assert.deepEqual(r.keys(), [
    ['lease.take', 'first'],
    ['viewer.open', 'first'],
    ['lease.take', 'second'],
    ['viewer.open', 'second']
  ])
})

test('a request made while the key is read again waits for it', async () => {
  const r = rig()
  await settle()
  r.it.asks = SECOND
  r.it.read = () => r.later(100, SECOND)
  const take = r.ask('lease.take', KEYED['lease.take'])
  await settle()
  const send = r.ask('clipboard.send', KEYED['clipboard.send'])
  await settle()
  assert.equal(r.sent.length, 1)
  await r.clock.advance(100)
  await Promise.all([take, send])
  assert.deepEqual(r.keys(), [['lease.take', 'first'], ['lease.take', 'second'], ['clipboard.send', 'second']])
})

test('a slow read holds only these requests, for 2 s, and then they go with no key', async () => {
  const r = rig({ read: () => new Promise(() => {}) })
  const take = r.ask('lease.take', KEYED['lease.take'])
  const port = r.ask('project.port', KEYED['project.port'])
  const output = r.ask('project.output', KEYED['project.output'])
  void r.ask('viewer.input', OTHERS['viewer.input'])
  await r.clock.advance(1999)
  assert.deepEqual(r.sent.map((call) => call.name), ['viewer.input'])
  await r.clock.advance(1)
  assert.deepEqual(r.keys().slice(1), [
    ['lease.take', 'null'],
    ['project.port', 'empty'],
    ['project.output', 'null']
  ])
  await r.clock.advance(2000) // each refusal reads the key again, which takes as long
  assert.deepEqual([await take, await port, await output], [REFUSED, REFUSED, REFUSED])
})

for (const [how, options] of [
  ['fails', { read: () => Promise.reject(new Error('vault')) }],
  ['finds none', { read: async () => null }],
  ['finds an empty one', { read: async () => '' }],
  ['cannot be made, there being no secrets', { secrets: false }]
] as const) {
  test(`when the read ${how}, the requests go with no key and the worker decides`, async () => {
    const r = rig(options)
    await settle()
    // Only `project.run` and `project.port` must have one: theirs is empty, which is refused.
    assert.deepEqual(await r.ask('project.run', KEYED['project.run']), REFUSED)
    assert.deepEqual(r.keys(), [['project.run', 'empty'], ['project.run', 'empty']])
    r.sent.length = 0
    await r.ask('lease.take', KEYED['lease.take'])
    assert.deepEqual(r.keys()[0], ['lease.take', 'null'])
    assert.ok(r.sent[0]!.at === 0, 'nothing is waited for')
  })
}

test('a take pressed before the key has been read waits for it and goes once', async () => {
  let have: (key: string) => void = () => {}
  const r = rig({ read: () => new Promise((resolve) => (have = resolve)) })
  const take = r.ask('lease.take', KEYED['lease.take'])
  await r.clock.advance(1500)
  assert.equal(r.sent.length, 0)
  have(FIRST)
  assert.deepEqual(await take, done(null))
  assert.deepEqual(r.keys(), [['lease.take', 'first']])
})

test('the time limits stay with their requests', async () => {
  const r = rig()
  await settle()
  await r.ask('viewer.open', KEYED['viewer.open'])
  await r.ask('lease.take', KEYED['lease.take'])
  assert.deepEqual(r.sent.map((call) => call.options), [{ timeoutMs: 10_000 }, undefined])
})
