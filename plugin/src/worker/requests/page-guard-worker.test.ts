import { afterEach, assert, test } from 'orca/testing'
import { PAGE_KEY_SECRET } from '../../protocol.ts'
import { REMOTE_TOKENS_KEY } from '../remote/store.ts'
import { createFakeDaemon } from '../testing/fake-daemon.ts'
import { startWorker, stopRig, until, waitHealth, type Rig, type StartOptions } from '../testing/rig.ts'
import { daemonOrphan, daemonSnapshot, daemonSpace, humanLease } from '../testing/wire.ts'
import { GUARDED_REQUESTS, type GuardedName } from './page-guard.ts'

const NOT_FROM_PAGE_ANSWER = {
  ok: false,
  error: { code: 'not_from_page', message: 'Press it again in Pasokon.' }
}

const INPUTS: Record<GuardedName, Record<string, unknown>> = {
  'lease.take': { spaceId: 'app' },
  'lease.handBack': { spaceId: 'app', epoch: 1, note: 'note' },
  'viewer.open': { spaceId: 'app', profile: 'panel', codecs: ['jpeg'], takeOver: true },
  'external.prepare': { spaceId: 'app' },
  'clipboard.send': { spaceId: 'app' },
  'clipboard.fetch': { spaceId: 'app' },
  'space.run': { spaceId: 'app', op: 'delete' },
  'orphan.run': { runtimeId: 'r1', op: 'delete' },
  'space.create': { name: 'New', workspaceId: null, source: { kind: 'docker' } },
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

const NO_KEYS = [['none', {}], ['null', { pageKey: null }], ['empty', { pageKey: '' }], ['wrong', { pageKey: 'wrong-key' }]] as const
const DOCKER = INPUTS['space.create']
const remote = (url: string) => ({ name: 'Far', workspaceId: null, source: { kind: 'remote', url, token: 'made-up-token' } })

let rig: Rig | null = null
afterEach(async () => {
  await stopRig(rig)
  rig = null
})

// Each request here writes its own key, or none: the rig must not put one in.
async function ready(options: StartOptions = {}): Promise<Rig> {
  rig = await startWorker({ ...options, keyed: false })
  await waitHealth(rig)
  await until(
    () => rig!.host.data().secrets[PAGE_KEY_SECRET],
    (value) => typeof value === 'string'
  )
  return rig
}

test('every guarded request name refuses a wrong key before any service call', async () => {
  const r = await ready()
  for (const name of Object.keys(GUARDED_REQUESTS) as GuardedName[]) {
    const before = r.requests().length
    const input = { ...INPUTS[name], pageKey: 'wrong-key' }
    const answer = await r.worker.request(name as 'lease.take', input as never)
    assert.deepEqual(answer, NOT_FROM_PAGE_ANSWER, name)
    assert.equal(r.requests().length, before, `${name} sent a request`)
  }
})

test('lease.handBack with a wrong key sends nothing to the service', async () => {
  const r = await ready()
  const before = r.requests().filter((request) => request.path.endsWith('/hand-back')).length
  const answer = await r.worker.request('lease.handBack', {
    spaceId: 'app',
    epoch: 1,
    note: 'note',
    pageKey: 'wrong-key'
  })
  assert.deepEqual(answer, NOT_FROM_PAGE_ANSWER)
  assert.equal(
    r.requests().filter((request) => request.path.endsWith('/hand-back')).length,
    before
  )
})

const AS_THE_PERSON = [
  ['lease.handBack', { spaceId: 'app', epoch: 2, note: '' }],
  ['lease.take', { spaceId: 'app' }],
  ['viewer.open', { spaceId: 'app', profile: 'panel', codecs: ['jpeg'], takeOver: true }],
  ['space.run', { spaceId: 'app', op: 'delete' }],
  ['space.run', { spaceId: 'app', op: 'reset' }],
  ['orphan.run', { runtimeId: 'r1', op: 'delete' }]
] as const

test('without the key, nothing of a person in control changes: lease, viewer, computers', async () => {
  const r = await ready({
    daemon: await createFakeDaemon({
      snapshot: daemonSnapshot({
        spaces: [daemonSpace('app', { lease: humanLease() })],
        orphans: [daemonOrphan('r1')],
        running: 1
      })
    })
  })
  const pageKey = r.host.data().secrets[PAGE_KEY_SECRET] as string
  const opened = await r.worker.request(
    'viewer.open',
    { spaceId: 'app', profile: 'panel', codecs: ['jpeg'], takeOver: true, pageKey },
    { panel: 'panel' }
  )
  assert.ok(opened.ok)
  const viewerId = opened.value.viewerId
  const before = structuredClone(await r.worker.request('state.get'))
  assert.equal(before.spaces[0]!.lease.owner, 'human')
  assert.equal(before.orphans.length, 1)
  const acted = () =>
    r.requests().filter((request) => request.method === 'POST' && /^\/v1\/operator\/(spaces|orphans)\//.test(request.path)).length
  const sent = acted()
  for (const [name, input] of AS_THE_PERSON) {
    for (const [how, key] of [['none', {}], ['empty', { pageKey: '' }], ['wrong', { pageKey: 'wrong-key' }]] as const) {
      const answer = await r.worker.request(name as 'lease.take', { ...input, ...key } as never, { panel: 'tab' })
      assert.deepEqual(answer, NOT_FROM_PAGE_ANSWER, `${name} ${JSON.stringify(input)}, key ${how}`)
    }
  }
  await new Promise((resolve) => setTimeout(resolve, 200)) // one sent all the same would have arrived by now
  assert.equal(acted(), sent, 'nothing was asked of the service')
  assert.deepEqual(await r.worker.request('state.get'), before)
  const beat = await r.worker.request('viewer.heartbeat', { viewerId, lastSeq: 0, needKey: false }, { panel: 'panel' })
  assert.equal(beat.viewer, 'live')
  assert.deepEqual(r.worker.posts.filter((post) => post.event === 'viewer.ended'), [])
})

test('a strict request puts a lost key back, so that the repeat works', async () => {
  const r = await ready()
  const pageKey = r.host.data().secrets[PAGE_KEY_SECRET] as string
  const written = () => r.host.callsOf('secrets.set').length
  const before = written()
  r.host.respond('secrets.get', { value: null }) // lost: `data()` is a copy, so nothing can be deleted there
  const first = await r.worker.request('project.port', { spaceId: 'app', port: null, pageKey: '' })
  assert.deepEqual(first, NOT_FROM_PAGE_ANSWER)
  assert.equal(written(), before + 1, 'the key is written again')
  const second = await r.worker.request('project.port', { spaceId: 'app', port: null, pageKey })
  assert.ok(second.ok || second.error.code !== 'not_from_page')
})

test('adding a computer and reading its console are refused without the key', async () => {
  const r = await ready()
  const asked = () => r.requests().filter((request) => /\/operator\/spaces(\/[^/]+\/logs)?$/.test(request.path)).length
  const hosted = (method: string) => r.host.callsOf(method).length
  const before = { asked: asked(), protection: hosted('secrets.protection'), set: hosted('secrets.set') }
  // An empty address would be `invalid_input`: the key is asked for before anything is looked at.
  const cases = [
    ['space.create', 'docker', DOCKER],
    ['space.create', 'remote', remote('https://box.example')],
    ['space.create', 'remote, no address', remote(' ')],
    ['space.logs', 'logs', INPUTS['space.logs']]
  ] as const
  for (const [name, what, input] of cases) {
    for (const [how, key] of NO_KEYS) {
      const answer = await r.worker.request(name as 'space.logs', { ...input, ...key } as never)
      // Never the input: it holds the token.
      assert.deepEqual(answer, NOT_FROM_PAGE_ANSWER, `${what}, key ${how}`)
    }
  }
  assert.deepEqual({ asked: asked(), protection: hosted('secrets.protection'), set: hosted('secrets.set') }, before)
  assert.equal(r.host.data().secrets[REMOTE_TOKENS_KEY], undefined)
})

test('where Orca cannot encrypt, a computer is added and its console read with no key', async () => {
  rig = await startWorker({ keyed: false, hostResults: { 'secrets.protection': { status: 'unavailable' } } })
  const r = rig
  await waitHealth(r)
  r.daemon.override = (request) => (request.path.endsWith('/logs') ? { json: { lines: ['one'], truncated: false } } : undefined)
  for (const [how, key] of NO_KEYS) {
    assert.deepEqual(
      await r.worker.request('space.logs', { spaceId: 'app', ...key } as never),
      { ok: true, value: { lines: ['one'], truncated: false } },
      how
    )
    assert.deepEqual(
      await r.worker.request('space.create', { ...DOCKER, ...key } as never),
      { ok: true, value: { spaceId: 'space-created' } },
      how
    )
  }
  // As before the key: a remote computer is not added where its token cannot be kept.
  const created = () => r.requests().filter((request) => request.method === 'POST' && request.path === '/v1/operator/spaces').length
  const before = created()
  assert.deepEqual(await r.worker.request('space.create', remote('https://box.example') as never), {
    ok: false,
    error: { code: 'backend_failed', message: 'Orca cannot keep the token safe on this Mac, so nothing was added.' }
  })
  assert.equal(created(), before)
})
