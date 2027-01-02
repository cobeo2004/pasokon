import { afterEach, assert, test } from 'orca/testing'
import type { Project } from '../../protocol.ts'
import { PAGE_KEY_SECRET } from '../../protocol.ts'
import { errorText } from '../../ui/core/result.ts'
import { startWorker, stopRig, until, waitHealth, type Rig } from '../testing/rig.ts'

const NOT_YET = { code: 'not_supported', message: "This isn't here yet." }
const INVALID = { code: 'invalid_input', message: errorText('invalid_input') }
const NOT_FROM_PAGE = { code: 'not_from_page', message: 'Press it again in Pasokon.' }

let rig: Rig | null = null
// A failing assertion must not print a page key.
const withoutKey = (input: unknown) => JSON.stringify(input, (name, value) => (name === 'pageKey' ? typeof value : value))
afterEach(async () => {
  await stopRig(rig)
  rig = null
})

// These tests say for themselves which key a request carries.
async function start(): Promise<Rig> {
  rig = await startWorker({ keyed: false })
  await waitHealth(rig)
  return rig
}

async function keyOf(r: Rig): Promise<string> {
  const value = await until(
    () => r.host.data().secrets[PAGE_KEY_SECRET],
    (candidate) => typeof candidate === 'string'
  )
  if (typeof value !== 'string') throw new Error('the page key was not written')
  return value
}

test('the project requests answer not_supported with the later sentence, and no daemon work', async () => {
  const r = await start()
  const pageKey = await keyOf(r)
  const before = r.requests().length
  const cases: [string, unknown][] = [
    ['project.run', { spaceId: 'app', op: 'sync', workspaceId: 'ws', pageKey }],
    ['project.run', { spaceId: 'app', op: 'setup', workspaceId: 'ws', pageKey }],
    ['project.run', { spaceId: 'app', op: 'start', workspaceId: null, pageKey }],
    ['project.run', { spaceId: 'app', op: 'stop', workspaceId: null, pageKey }],
    ['project.run', { spaceId: 'app', op: 'cancel', workspaceId: null, pageKey }],
    ['project.run', { spaceId: 'app', op: 'dismiss', workspaceId: null, pageKey }],
    ['project.output', { spaceId: 'app' }],
    ['project.port', { spaceId: 'app', port: null, pageKey }],
    ['project.port', { spaceId: 'app', port: 1024, pageKey }],
    ['project.port', { spaceId: 'app', port: 49151, pageKey }]
  ]
  for (const [name, input] of cases) {
    const answer = await r.worker.request(name as 'project.run', input as never)
    assert.deepEqual(answer, { ok: false, error: NOT_YET }, `${name} ${withoutKey(input)}`)
  }
  assert.equal(r.requests().length, before)
})

test('project.run takes a workspace for sync and setup and none for the other ops', async () => {
  const r = await start()
  const pageKey = await keyOf(r)
  const bad: [string, unknown][] = [
    ...(['sync', 'setup'] as const).map((op): [string, unknown] => [
      'project.run',
      { spaceId: 'app', op, workspaceId: null, pageKey }
    ]),
    ...(['sync', 'setup'] as const).map((op): [string, unknown] => [
      'project.run',
      { spaceId: 'app', op, workspaceId: '', pageKey }
    ]),
    ['project.run', { spaceId: 'app', op: 'sync', pageKey }],
    ...(['start', 'stop', 'cancel', 'dismiss'] as const).map((op): [string, unknown] => [
      'project.run',
      { spaceId: 'app', op, workspaceId: 'ws', pageKey }
    ]),
    ...(['start', 'stop', 'cancel', 'dismiss'] as const).map((op): [string, unknown] => [
      'project.run',
      { spaceId: 'app', op, workspaceId: '', pageKey }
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
    ['project.output', null],
    ['project.output', {}],
    ['project.output', { spaceId: '' }],
    ['project.output', { spaceId: 3 }],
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

test('project.run and project.port check the page key before the other input', async () => {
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
