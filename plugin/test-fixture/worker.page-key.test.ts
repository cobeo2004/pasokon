// The stand-in's page key: what it asks of the requests only a person may make. No assertion here
// prints a key.

import { afterEach, assert, test } from 'orca/testing'
import { PAGE_KEY_SECRET, type Result } from '../src/protocol.ts'
import type { KeyedRequest } from '../src/ui/view/surface/page-key.ts'
import { createPageKey, GUARDED, NEEDS_SECRETS } from './worker/page-key.ts'
import { start, stopWorker } from './worker/rig.ts'

afterEach(stopWorker)

const INPUTS: Record<KeyedRequest, object> = {
  'lease.take': { spaceId: 'app' },
  'lease.handBack': { spaceId: 'app', epoch: 2, note: '' },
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
const names = Object.keys(INPUTS) as KeyedRequest[]
const codeOf = (answer: Result<unknown>) => (answer.ok ? 'ok' : answer.error.code)

/** A worker asked as a shell would: nothing is added to what a test writes. */
async function bare() {
  const f = await start({ keyed: false })
  const key = () => f.w.host.data().secrets[PAGE_KEY_SECRET] as string | undefined
  const ask = (name: KeyedRequest, pageKey?: unknown) =>
    f.w.request(name as 'lease.take', { ...INPUTS[name], ...(pageKey !== undefined && { pageKey }) } as never) as Promise<Result<unknown>>
  const calls = () => f.w.request('fixture.calls')
  return { ...f, key, ask, calls }
}

test('a key is written at start, and each worker writes another', async () => {
  const first = (await bare()).key()
  stopWorker()
  const second = (await bare()).key()
  assert.ok(typeof first === 'string' && first.length >= 32, 'a key was written')
  assert.ok(typeof second === 'string' && second !== first, 'the next one is another')
})

test('a missing, empty or wrong key is refused by each request only a person may make, and nothing changes', async () => {
  const f = await bare()
  assert.deepEqual(Object.keys(GUARDED).sort(), [...names].sort())
  await f.w.request('fixture.set', { name: 'human-in-control' })
  const before = structuredClone(await f.state())
  for (const name of names) {
    for (const [how, pageKey] of [['missing', undefined], ['null', null], ['empty', ''], ['wrong', 'wrong-key']] as const) {
      assert.equal(codeOf(await f.ask(name, pageKey)), 'not_from_page', `${name}, ${how}`)
    }
  }
  assert.deepEqual(await f.state(), before)
  assert.deepEqual(f.ended(), [])
})

test('with the key each is answered, and the log notes the key apart from the input', async () => {
  const f = await bare()
  await f.w.request('fixture.clear')
  const key = f.key()!
  assert.equal(codeOf(await f.ask('lease.take', key)), 'ok')
  assert.equal(codeOf(await f.ask('lease.handBack', 'wrong-key')), 'not_from_page')
  assert.deepEqual(await f.calls(), [
    { name: 'lease.take', input: INPUTS['lease.take'], keyed: true },
    { name: 'lease.handBack', input: INPUTS['lease.handBack'] }
  ])
  assert.equal(JSON.stringify(await f.calls()).includes(key), false, 'the log has no key')
})

test('page_key gives a new key, as a restart does: the old one is refused', async () => {
  const f = await bare()
  const old = f.key()!
  assert.ok((await f.w.request('fixture.act', { do: 'page_key' })).ok)
  assert.ok(f.key() !== old, 'another key is written')
  assert.equal(codeOf(await f.ask('lease.take', old)), 'not_from_page')
  assert.equal(codeOf(await f.ask('lease.take', f.key())), 'ok')
})

test('no_secrets is a Mac that cannot encrypt: no key to read, none asked for, the strict ones say why', async () => {
  const f = await bare()
  assert.ok((await f.w.request('fixture.act', { do: 'no_secrets' })).ok)
  assert.ok(f.key() === undefined, 'there is no key to read')
  for (const name of names.filter((name) => GUARDED[name] === 'soft')) {
    assert.ok(codeOf(await f.ask(name)) !== 'not_from_page', name)
  }
  for (const name of names.filter((name) => GUARDED[name] === 'strict')) {
    const answer = await f.ask(name, '')
    assert.deepEqual(answer, { ok: false, error: { code: 'not_supported', message: NEEDS_SECRETS } }, name)
  }
})

test('a store that refuses the key counts as a Mac that cannot encrypt', async () => {
  const refuses = async () => { throw new Error('no keyring') }
  const key = createPageKey({ secrets: { set: refuses, delete: refuses } } as never)
  await new Promise((resolve) => setTimeout(resolve, 0))
  assert.equal(key.refusal('lease.take', null), null)
  key.cannotKeep() // its failed delete is no unhandled rejection either
})

test('page_key on a Mac that cannot encrypt gives no key and asks for none', async () => {
  const f = await bare()
  for (const act of ['no_secrets', 'page_key'] as const) assert.ok((await f.w.request('fixture.act', { do: act })).ok)
  assert.ok(f.key() === undefined, 'there is no key to read')
  assert.ok(codeOf(await f.ask('lease.take')) !== 'not_from_page')
  assert.deepEqual(await f.ask('project.port', ''), { ok: false, error: { code: 'not_supported', message: NEEDS_SECRETS } })
})
