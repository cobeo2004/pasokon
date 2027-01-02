import { afterEach, assert, test } from 'orca/testing'
import type { Project } from '../../protocol.ts'
import { PAGE_KEY_SECRET } from '../../protocol.ts'
import { errorText } from '../../ui/core/result.ts'
import { fakeClock } from '../../ui/testing/fake-clock.ts'
import type { Client } from '../daemon/client.ts'
import type { Workspaces } from '../workspaces/list.ts'
import { createProjectRequests } from './project.ts'
import { startWorker, stopRig, until, waitHealth, type Rig } from '../testing/rig.ts'

const INVALID = { code: 'invalid_input', message: errorText('invalid_input') }
const NOT_FROM_PAGE = { code: 'not_from_page', message: 'Press it again in Pasokon.' }
const NOT_READY = { code: 'not_ready', message: errorText('not_ready') }
const BACKEND_FAILED = { code: 'backend_failed', message: errorText('backend_failed') }
const NO_LOCAL = { code: 'no_local_workspace', message: errorText('no_local_workspace') }
const WS = { id: 'ws-local', name: 'local', path: '/tmp/pasokon-ws' }

let rig: Rig | null = null
// A failing assertion must not print a page key.
const withoutKey = (input: unknown) => JSON.stringify(input, (name, value) => (name === 'pageKey' ? typeof value : value))
afterEach(async () => {
  await stopRig(rig)
  rig = null
})

// These tests say for themselves which key a request carries.
async function open(options: Parameters<typeof startWorker>[0] = {}): Promise<Rig> {
  rig = await startWorker({ keyed: false, ...options })
  return rig
}

async function start(options: Parameters<typeof startWorker>[0] = {}): Promise<Rig> {
  const r = await open(options)
  await waitHealth(r)
  return r
}

async function keyOf(r: Rig): Promise<string> {
  const value = await until(
    () => r.host.data().secrets[PAGE_KEY_SECRET],
    (candidate) => typeof candidate === 'string'
  )
  if (typeof value !== 'string') throw new Error('the page key was not written')
  return value
}

const row = (id: string, name: string, path: string, hostId: string | null = null) => ({
  id, kind: 'worktree', name, project: null, projectId: null, path, branch: null, hostId
})

test('project.run sends every op with its exact method, path and body', async () => {
  const r = await start()
  const pageKey = await keyOf(r)
  const ops: ['sync' | 'setup' | 'start' | 'stop' | 'cancel' | 'dismiss', string | null][] = [
    ['sync', 'ws-local'],
    ['setup', 'ws-local'],
    ['start', null],
    ['stop', null],
    ['cancel', null],
    ['dismiss', null]
  ]
  for (const [op, workspaceId] of ops) {
    const before = r.requests().length
    const answer = await r.worker.request('project.run', { spaceId: 'app', op, workspaceId, pageKey })
    assert.deepEqual(answer, { ok: true, value: null }, op)
    const sent = r.requests().slice(before).filter((request) => request.path.endsWith('/project/run'))
    assert.deepEqual(
      sent.map((request) => [request.method, request.path, request.body]),
      [['POST', '/v1/operator/spaces/app/project/run', {
        op,
        workspace: op === 'sync' || op === 'setup' ? WS : null
      }]],
      op
    )
  }
  assert.deepEqual(r.worker.logs, [])
})

test('project requests encode the space id in the path', async () => {
  const r = await start()
  const pageKey = await keyOf(r)
  const id = 'app/1 x'
  await r.worker.request('project.run', { spaceId: id, op: 'stop', workspaceId: null, pageKey })
  await r.worker.request('project.output', { spaceId: id, pageKey })
  await r.worker.request('project.port', { spaceId: id, port: 1024, pageKey })
  const paths = r.requests()
    .filter((request) => request.path.includes('app%2F1%20x'))
    .map((request) => [request.method, request.path])
  assert.deepEqual(paths, [
    ['POST', '/v1/operator/spaces/app%2F1%20x/project/run'],
    ['GET', '/v1/operator/spaces/app%2F1%20x/project/output'],
    ['PUT', '/v1/operator/spaces/app%2F1%20x/port']
  ])
})

test('a workspace made a moment ago is found after one refresh', async () => {
  const r = await start({ workspaceList: { workspaces: [], truncated: false } })
  const pageKey = await keyOf(r)
  r.host.respond('workspace.list', { workspaces: [row('ws-new', 'New', '/tmp/new')], truncated: false })
  const answer = await r.worker.request('project.run', {
    spaceId: 'app', op: 'sync', workspaceId: 'ws-new', pageKey
  })
  assert.deepEqual(answer, { ok: true, value: null })
  const sent = r.requests().find((request) => request.path.endsWith('/project/run'))!
  assert.deepEqual(sent.body, {
    op: 'sync',
    workspace: { id: 'ws-new', name: 'New', path: '/tmp/new' }
  })
})

test('a workspace that is not local or not found is no_local_workspace after one refresh', async () => {
  const r = await start({
    workspaceList: {
      workspaces: [row('ws-away', 'Far', '/tmp/far', 'ssh:box'), row('ws-rel', 'Rel', 'relative/path')],
      truncated: false
    }
  })
  const pageKey = await keyOf(r)
  const before = r.requests().filter((request) => request.path.endsWith('/project/run')).length
  for (const workspaceId of ['ws-away', 'ws-rel', 'ws-missing']) {
    const answer = await r.worker.request('project.run', {
      spaceId: 'app', op: 'setup', workspaceId, pageKey
    })
    assert.deepEqual(answer, { ok: false, error: NO_LOCAL }, workspaceId)
  }
  assert.equal(r.requests().filter((request) => request.path.endsWith('/project/run')).length, before)
})

test('the project requests answer not_ready at once when the daemon is not ready', async () => {
  const r = await open({ spawnBehavior: { kind: 'silent' } })
  const pageKey = await keyOf(r)
  const before = r.requests().length
  const cases: [string, unknown][] = [
    ['project.run', { spaceId: 'app', op: 'stop', workspaceId: null, pageKey }],
    ['project.output', { spaceId: 'app', pageKey }],
    ['project.port', { spaceId: 'app', port: null, pageKey }]
  ]
  for (const [name, input] of cases) {
    const answer = await r.worker.request(name as 'project.run', input as never)
    assert.deepEqual(answer, { ok: false, error: NOT_READY }, name)
  }
  assert.equal(r.requests().length, before)
})

test('each service code maps to its contract code with the service message', async () => {
  const r = await start()
  const pageKey = await keyOf(r)
  const cases: [number, string, string, string][] = [
    [404, 'space_not_found', 'Space not found.', 'space_not_found'],
    [409, 'space_not_running', 'The space is not running.', 'space_not_running'],
    [409, 'space_busy', 'The space is busy.', 'space_busy'],
    [409, 'human_in_control', 'A person has control.', 'human_in_control'],
    [403, 'path_not_allowed', 'This computer has no workspace yet. Ask the person to press Sync in Pasokon.', 'invalid_input'],
    [400, 'invalid_input', 'The request is not valid.', 'invalid_input'],
    [413, 'sync_too_large', 'This project has 12345 files and 210 MB. The limit is 5000 files and 100 MB.', 'sync_too_large'],
    [500, 'sync_failed', 'The project was not copied.', 'sync_failed'],
    [400, 'manifest_invalid', 'The .pasokon.json of this project is not valid.', 'manifest_invalid'],
    [409, 'port_blocked', "This port is reserved and can't be opened.", 'port_blocked'],
    [500, 'backend_failed', 'The operation timed out.', 'backend_failed']
  ]
  for (const [status, code, message, expected] of cases) {
    r.daemon.override = () => ({ status, json: { error: { code, message } } })
    const answer = await r.worker.request('project.run', {
      spaceId: 'app', op: 'stop', workspaceId: null, pageKey
    })
    assert.deepEqual(answer, { ok: false, error: { code: expected, message } }, code)
  }
  r.daemon.override = () => ({ status: 500, json: { error: { code: 'mystery', message: 'SECRET' } } })
  const unknown = await r.worker.request('project.output', { spaceId: 'app', pageKey })
  assert.deepEqual(unknown, { ok: false, error: BACKEND_FAILED })
  r.daemon.override = null
  assert.deepEqual(r.worker.logs, [])
})

test('human_in_control from lease, clipboard and space.run stays space_busy', async () => {
  const r = await start()
  const pageKey = await keyOf(r)
  r.daemon.override = () => ({
    status: 409,
    json: { error: { code: 'human_in_control', message: 'A person has control.' } }
  })
  const cases: [string, unknown][] = [
    ['lease.take', { spaceId: 'app', pageKey }],
    ['clipboard.send', { spaceId: 'app', pageKey }],
    ['space.run', { spaceId: 'app', op: 'stop', pageKey }]
  ]
  for (const [name, input] of cases) {
    const answer = await r.worker.request(name as 'lease.take', input as never)
    assert.deepEqual(answer, {
      ok: false,
      error: { code: 'space_busy', message: 'A person has control.' }
    }, name)
  }
})

test('a 403 without an envelope code is not_ready', async () => {
  const r = await start()
  const pageKey = await keyOf(r)
  r.daemon.override = () => ({ status: 403, raw: 'Forbidden.' })
  const answer = await r.worker.request('project.output', { spaceId: 'app', pageKey })
  assert.deepEqual(answer, { ok: false, error: NOT_READY })
})

test('a body that is not what we expect is backend_failed', async () => {
  const r = await start()
  const pageKey = await keyOf(r)
  const inputs: [string, unknown][] = [
    ['project.run', { spaceId: 'app', op: 'stop', workspaceId: null, pageKey }],
    ['project.port', { spaceId: 'app', port: null, pageKey }],
    ['project.output', { spaceId: 'app', pageKey }]
  ]
  for (const body of [null, [], 'ok', 3]) {
    r.daemon.override = () => ({ json: body })
    for (const [name, input] of inputs) {
      const answer = await r.worker.request(name as 'project.run', input as never)
      assert.deepEqual(answer, { ok: false, error: BACKEND_FAILED }, `${name} ${String(body)}`)
    }
  }
  for (const body of [
    null,
    {},
    { lines: 'one', truncated: false },
    { lines: ['one'], truncated: 'false' },
    { lines: ['one'] }
  ]) {
    r.daemon.override = () => ({ json: body })
    const answer = await r.worker.request('project.output', { spaceId: 'app', pageKey })
    assert.deepEqual(answer, { ok: false, error: BACKEND_FAILED }, String(body))
  }
  r.daemon.override = () => ({ json: { lines: ['one'], truncated: true, extra: 1 } })
  assert.deepEqual(
    await r.worker.request('project.output', { spaceId: 'app', pageKey }),
    { ok: true, value: { lines: ['one'], truncated: true } }
  )
})

test('each project request gives up when its worker limit runs out', async () => {
  const r = await start()
  const pageKey = await keyOf(r)
  const cases: [string, unknown, number][] = [
    ['project.run', { spaceId: 'app', op: 'stop', workspaceId: null, pageKey }, 30_000],
    ['project.output', { spaceId: 'app', pageKey }, 15_000],
    ['project.port', { spaceId: 'app', port: null, pageKey }, 40_000]
  ]
  for (const [name, input, limit] of cases) {
    r.daemon.override = () => new Promise(() => {})
    let answered = false
    const pending = r.worker.request(name as 'project.run', input as never)
    void pending.then(() => {
      answered = true
    })
    await r.clock.advance(limit - 1)
    await new Promise<void>((resolve) => setImmediate(resolve))
    assert.equal(answered, false, `${name} gave up early`)
    await r.clock.advance(1)
    assert.deepEqual(await pending, { ok: false, error: NOT_READY }, name)
  }
  r.daemon.override = null
})

test('project.run takes a workspace for sync and setup and none for the other ops', async () => {
  const r = await start()
  const pageKey = await keyOf(r)
  const bad: [string, unknown][] = [
    ...(['sync', 'setup'] as const).map((op): [string, unknown] => [
      'project.run', { spaceId: 'app', op, workspaceId: null, pageKey }
    ]),
    ...(['sync', 'setup'] as const).map((op): [string, unknown] => [
      'project.run', { spaceId: 'app', op, workspaceId: '', pageKey }
    ]),
    ['project.run', { spaceId: 'app', op: 'sync', pageKey }],
    ...(['start', 'stop', 'cancel', 'dismiss'] as const).map((op): [string, unknown] => [
      'project.run', { spaceId: 'app', op, workspaceId: 'ws', pageKey }
    ]),
    ...(['start', 'stop', 'cancel', 'dismiss'] as const).map((op): [string, unknown] => [
      'project.run', { spaceId: 'app', op, workspaceId: '', pageKey }
    ]),
    ['project.run', { spaceId: 'app', op: 'stop', pageKey }]
  ]
  for (const [name, input] of bad) {
    const answer = await r.worker.request(name as 'project.run', input as never)
    assert.deepEqual(answer, { ok: false, error: INVALID }, `${name} ${withoutKey(input)}`)
  }
})

test('the project requests check their input strictly after the page key', async () => {
  const r = await start()
  const pageKey = await keyOf(r)
  const bad: [string, unknown][] = [
    ['project.run', { spaceId: '', op: 'sync', workspaceId: 'ws', pageKey }],
    ['project.run', { spaceId: 3, op: 'sync', workspaceId: 'ws', pageKey }],
    ['project.run', { spaceId: 'app', op: 'build', workspaceId: 'ws', pageKey }],
    ['project.run', { spaceId: 'app', op: 1, workspaceId: 'ws', pageKey }],
    ['project.output', { spaceId: '', pageKey }],
    ['project.output', { spaceId: 3, pageKey }],
    ['project.port', { spaceId: '', port: null, pageKey }],
    ['project.port', { spaceId: 'app', pageKey }],
    ['project.port', { spaceId: 'app', port: '5173', pageKey }],
    ['project.port', { spaceId: 'app', port: 1023, pageKey }],
    ['project.port', { spaceId: 'app', port: 49152, pageKey }],
    ['project.port', { spaceId: 'app', port: 5173.5, pageKey }]
  ]
  for (const [name, input] of bad) {
    const answer = await r.worker.request(name as 'project.run', input as never)
    assert.deepEqual(answer, { ok: false, error: INVALID }, `${name} ${withoutKey(input)}`)
  }
})

test('project.run, project.output and project.port check the page key before the other input', async () => {
  const r = await start()
  const run = { spaceId: 'app', op: 'sync', workspaceId: 'ws' }
  const port = { spaceId: 'app', port: null }
  const cases: [string, unknown][] = [
    ['project.run', { ...run }],
    ['project.run', { ...run, pageKey: null }],
    ['project.run', { ...run, pageKey: '' }],
    ['project.run', { ...run, pageKey: 3 }],
    ['project.run', { ...run, pageKey: 'wrong-key' }],
    ['project.run', { ...run, pageKey: 'k'.repeat(64) }],
    ['project.run', { spaceId: '', op: 'sync', workspaceId: null, pageKey: '' }],
    ['project.output', { spaceId: 'app' }],
    ['project.output', { spaceId: 'app', pageKey: null }],
    ['project.output', { spaceId: 'app', pageKey: '' }],
    ['project.output', { spaceId: 'app', pageKey: 'wrong-key' }],
    ['project.output', { spaceId: '', pageKey: 'wrong-key' }],
    ['project.port', { ...port }],
    ['project.port', { ...port, pageKey: null }],
    ['project.port', { ...port, pageKey: '' }],
    ['project.port', { ...port, pageKey: 3 }],
    ['project.port', { ...port, pageKey: 'wrong-key' }],
    ['project.port', { ...port, pageKey: 'k'.repeat(64) }],
    ['project.port', { spaceId: '', port: 5173, pageKey: 'wrong-key' }],
    ['project.run', null],
    ['project.run', []],
    ['project.run', {}],
    ['project.output', null],
    ['project.output', []],
    ['project.output', {}],
    ['project.port', null],
    ['project.port', []],
    ['project.port', {}]
  ]
  for (const [name, input] of cases) {
    const answer = await r.worker.request(name as 'project.run', input as never)
    assert.deepEqual(answer, { ok: false, error: NOT_FROM_PAGE }, `${name} ${withoutKey(input)}`)
  }
})

test('a project manifest ok case carries the start flag', () => {
  const project: Project = {
    synced: null,
    manifest: { kind: 'ok', previewPort: 5173, start: true },
    job: null,
    ready: false,
    server: null,
    failure: null,
    port: null
  }
  assert.deepEqual(project.manifest, { kind: 'ok', previewPort: 5173, start: true })
  const stopped: Project['manifest'] = { kind: 'ok', previewPort: null, start: false }
  assert.equal(stopped?.kind === 'ok' ? stopped.start : null, false)
})

test('PAGE_KEY_SECRET names the page key secret', () => {
  assert.equal(PAGE_KEY_SECRET, 'pageKey')
})

test('a workspace list that Orca does not give in time starts no copy later', async () => {
  const clock = fakeClock(0)
  const posts: unknown[] = []
  let known = false
  let give = (): void => {}
  const project = createProjectRequests({
    clock,
    client: {
      ready: () => true,
      post: (path: string) => (posts.push(path), Promise.resolve({ ok: true, body: {} }))
    } as unknown as Client,
    workspaces: {
      findLocal: () => (known ? row('ws-new', 'New', '/tmp/new') : null),
      refresh: () => new Promise((resolve) => (give = () => ((known = true), resolve(null))))
    } as unknown as Workspaces
  })
  const pending = project.run({ spaceId: 'app', op: 'sync', workspaceId: 'ws-new' })
  await clock.advance(3_000)
  await clock.advance(20_000)
  give()
  assert.deepEqual(await pending, { ok: false, error: NO_LOCAL })
  assert.deepEqual(posts, [])
})
