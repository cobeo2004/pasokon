import { afterEach, assert, test } from 'orca/testing'
import type { PluginRequests } from 'orca'
import type { Snapshot } from '../src/protocol.ts'
import { start, stopWorker } from './worker/rig.ts'

afterEach(stopWorker)

test('state.get answers the chosen scenario, and a new choice has a higher rev', async () => {
  const f = await start()
  const first = await f.state()
  assert.equal(first.spaces[0]!.lease.owner, 'agent')
  assert.ok((await f.w.request('fixture.set', { name: 'agent-asks' })).ok)
  const second = await f.state()
  assert.equal(second.spaces[0]!.lease.owner, 'agent_requested_human')
  assert.ok(second.rev > first.rev)
  const posted = f.w.posts.filter((p) => p.event === 'state.changed').at(-1)!.payload as Snapshot
  assert.equal(posted.rev, second.rev)
  assert.equal((await f.w.request('fixture.set', { name: 'nope' })).ok, false)
})

test('fixture.calls lists what the UI sent, in order, until cleared', async () => {
  const f = await start()
  await f.state()
  await f.w.request('lease.take', { spaceId: 'app' })
  assert.deepEqual(await f.w.request('fixture.calls'), [
    { name: 'state.get', input: null },
    { name: 'lease.take', input: { spaceId: 'app' }, keyed: true }
  ])
  await f.w.request('fixture.clear')
  assert.deepEqual(await f.w.request('fixture.calls'), [])
})

test("fixture.act changes only pasokon's health, and posts it", async () => {
  const f = await start()
  await f.w.request('lease.take', { spaceId: 'app' })
  // A copy: the answer is the worker's own object.
  const before = structuredClone(await f.state())
  assert.ok((await f.w.request('fixture.act', { do: 'health', like: 'not-ready' })).ok, 'no viewer is needed')
  const after = await f.state()
  assert.equal(after.health.state, 'blocked')
  assert.deepEqual(after.spaces, before.spaces)
  assert.ok(after.rev > before.rev)
  await f.w.request('fixture.act', { do: 'health', like: 'agent-working' })
  assert.equal((await f.state()).health.state, 'ok')
})

test('start and create stop at the limit', async () => {
  const f = await start()
  await f.w.request('fixture.set', { name: 'limit-reached' })
  const started = await f.w.request('space.run', { spaceId: 'app', op: 'start' })
  assert.equal(!started.ok && started.error.code, 'space_limit_reached')
  const made = await f.w.request('space.create', { name: 'New one', workspaceId: null, source: { kind: 'docker' } })
  assert.equal(!made.ok && made.error.code, 'space_limit_reached')
  assert.ok((await f.w.request('space.run', { spaceId: 'docs', op: 'stop' })).ok)
  assert.ok((await f.w.request('space.run', { spaceId: 'app', op: 'start' })).ok)
})

// A Record, so a request added to the contract fails tsc here until the fixture answers it.
const EVERY: { [K in Exclude<keyof PluginRequests, `fixture.${string}`>]: PluginRequests[K] extends { input: infer I } ? I : null } = {
  'state.get': null,
  'setup.recheck': null,
  'setup.run': { check: 'image' },
  'setup.copyCommand': { check: 'sidecar' },
  'space.create': { name: 'n', workspaceId: null, source: { kind: 'remote', url: 'u', token: 'SECRET-TOKEN' }, pageKey: null },
  'space.run': { spaceId: 'app', op: 'keep', pageKey: null },
  'space.logs': { spaceId: 'app', pageKey: null },
  'orphan.run': { runtimeId: 'r1', op: 'stop', pageKey: null },
  'lease.take': { spaceId: 'app', pageKey: null },
  'lease.handBack': { spaceId: 'app', epoch: 1, note: 'SECRET-NOTE', pageKey: null },
  'viewer.open': { spaceId: 'app', profile: 'tab', codecs: ['h264'], takeOver: true, pageKey: null },
  'viewer.setProfile': { viewerId: 'x', profile: 'tab' },
  'viewer.heartbeat': { viewerId: null, lastSeq: 0, needKey: false },
  'viewer.close': { viewerId: 'x' },
  'viewer.input': { viewerId: 'x', epoch: 1, events: [{ kind: 'key', key: 'SECRET-KEY', code: 'KeyS', down: true, repeat: false, mods: [] }] },
  'tab.open': { spaceId: 'app' },
  'external.prepare': { spaceId: 'app', pageKey: null },
  'clipboard.send': { spaceId: 'app', pageKey: null },
  'clipboard.fetch': { spaceId: 'app', pageKey: null },
  'teleport.apps': { spaceId: 'app' },
  'teleport.plan': { spaceId: 'app', appId: 'a' },
  'teleport.run': { spaceId: 'app', planId: 'p', include: [] },
  'project.run': { spaceId: 'app', op: 'sync', workspaceId: 'ws', pageKey: 'k' },
  'project.output': { spaceId: 'app', pageKey: null },
  'project.port': { spaceId: 'app', port: null, pageKey: 'k' },
  'credential.list': { pageKey: null },
  'credential.save': {
    id: null,
    draft: { name: 'n', notes: '', policy: 'ask_per_session', workspaceId: null, what: { kind: 'env_bundle', keys: ['A'] } },
    secretsId: null,
    pageKey: 'k'
  },
  'credential.delete': { id: 'c1', pageKey: 'k' },
  'credential.answer': { approvalId: 'a1', answer: 'once', pageKey: 'k' },
  'credential.revoke': null,
  'credential.leftOver': { workspaceId: 'ws', op: 'keep', pageKey: 'k' }
}

test('every request in the contract is answered, and nothing sent is logged', async () => {
  const f = await start()
  for (const [name, input] of Object.entries(EVERY)) await f.w.request(name as 'state.get', (input ?? undefined) as never)
  assert.ok(f.w.logs.every((line) => !line.includes('SECRET')), f.w.logs.join('\n'))
  assert.deepEqual(f.w.refusals, [])
})

test('no two computers share an id, after a create, a delete and another create', async () => {
  const f = await start()
  // A copy: the answer is the worker's own object, which grows.
  const before = structuredClone(await f.state()).spaces
  const create = async () => {
    const made = await f.w.request('space.create', { name: 'n', workspaceId: null, source: { kind: 'docker' } })
    assert.ok(made.ok)
    return made.value.spaceId
  }
  // Room under the limit for what is made.
  for (const { id } of before.slice(1)) assert.ok((await f.w.request('space.run', { spaceId: id, op: 'stop' })).ok)
  const first = await create()
  assert.equal(first, `new-${before.length + 1}`, 'numbered from how many there were')
  assert.ok((await f.w.request('space.run', { spaceId: before[0]!.id, op: 'delete' })).ok)
  const second = await create()
  assert.notEqual(second, first)
  const ids = (await f.state()).spaces.map((space) => space.id)
  assert.equal(new Set(ids).size, ids.length)
})
