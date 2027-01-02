import { afterEach, assert, test } from 'orca/testing'
import type { Project } from '../../protocol.ts'
import { PAGE_KEY_SECRET } from '../../protocol.ts'
import { errorText } from '../../ui/core/result.ts'
import { startWorker, stopRig, waitHealth, type Rig } from '../testing/rig.ts'

const NOT_YET = { code: 'not_supported', message: "This isn't here yet." }
const INVALID = { code: 'invalid_input', message: errorText('invalid_input') }

let rig: Rig | null = null
afterEach(async () => {
  await stopRig(rig)
  rig = null
})

async function start(): Promise<Rig> {
  rig = await startWorker()
  await waitHealth(rig)
  return rig
}

test('the project requests answer not_supported with the later sentence, and no daemon work', async () => {
  const r = await start()
  const before = r.requests().length
  const cases: [string, unknown][] = [
    ['project.run', { spaceId: 'app', op: 'sync', workspaceId: 'ws', pageKey: 'k' }],
    ['project.run', { spaceId: 'app', op: 'setup', workspaceId: 'ws', pageKey: 'k' }],
    ['project.run', { spaceId: 'app', op: 'start', workspaceId: null, pageKey: 'k' }],
    ['project.run', { spaceId: 'app', op: 'stop', workspaceId: null, pageKey: 'k' }],
    ['project.run', { spaceId: 'app', op: 'cancel', workspaceId: null, pageKey: 'k' }],
    ['project.run', { spaceId: 'app', op: 'dismiss', workspaceId: null, pageKey: 'k' }],
    ['project.output', { spaceId: 'app' }],
    ['project.port', { spaceId: 'app', port: null, pageKey: 'k' }],
    ['project.port', { spaceId: 'app', port: 1024, pageKey: 'k' }],
    ['project.port', { spaceId: 'app', port: 49151, pageKey: 'k' }]
  ]
  for (const [name, input] of cases) {
    const answer = await r.worker.request(name as 'project.run', input as never)
    assert.deepEqual(answer, { ok: false, error: NOT_YET }, `${name} ${JSON.stringify(input)}`)
  }
  assert.equal(r.requests().length, before)
})

test('project.run takes a workspace for sync and setup and none for the other ops', async () => {
  const r = await start()
  const bad: [string, unknown][] = [
    ...(['sync', 'setup'] as const).map((op): [string, unknown] => [
      'project.run',
      { spaceId: 'app', op, workspaceId: null, pageKey: 'k' }
    ]),
    ...(['sync', 'setup'] as const).map((op): [string, unknown] => [
      'project.run',
      { spaceId: 'app', op, workspaceId: '', pageKey: 'k' }
    ]),
    ['project.run', { spaceId: 'app', op: 'sync', pageKey: 'k' }],
    ...(['start', 'stop', 'cancel', 'dismiss'] as const).map((op): [string, unknown] => [
      'project.run',
      { spaceId: 'app', op, workspaceId: 'ws', pageKey: 'k' }
    ]),
    ...(['start', 'stop', 'cancel', 'dismiss'] as const).map((op): [string, unknown] => [
      'project.run',
      { spaceId: 'app', op, workspaceId: '', pageKey: 'k' }
    ]),
    ['project.run', { spaceId: 'app', op: 'stop', pageKey: 'k' }]
  ]
  for (const [name, input] of bad) {
    const answer = await r.worker.request(name as 'project.run', input as never)
    assert.deepEqual(answer, { ok: false, error: INVALID }, `${name} ${JSON.stringify(input)}`)
  }
})

test('the project requests check their input strictly, including pageKey', async () => {
  const r = await start()
  const bad: [string, unknown][] = [
    ['project.run', null],
    ['project.run', []],
    ['project.run', {}],
    ['project.run', { spaceId: '', op: 'sync', workspaceId: 'ws', pageKey: 'k' }],
    ['project.run', { spaceId: 3, op: 'sync', workspaceId: 'ws', pageKey: 'k' }],
    ['project.run', { spaceId: 'app', op: 'build', workspaceId: 'ws', pageKey: 'k' }],
    ['project.run', { spaceId: 'app', op: 1, workspaceId: 'ws', pageKey: 'k' }],
    ['project.run', { spaceId: 'app', op: 'sync', workspaceId: 'ws' }],
    ['project.run', { spaceId: 'app', op: 'sync', workspaceId: 'ws', pageKey: '' }],
    ['project.run', { spaceId: 'app', op: 'sync', workspaceId: 'ws', pageKey: 3 }],
    ['project.run', { spaceId: 'app', op: 'stop', workspaceId: null, pageKey: null }],
    ['project.output', null],
    ['project.output', {}],
    ['project.output', { spaceId: '' }],
    ['project.output', { spaceId: 3 }],
    ['project.port', null],
    ['project.port', {}],
    ['project.port', { spaceId: '', port: null, pageKey: 'k' }],
    ['project.port', { spaceId: 'app', pageKey: 'k' }],
    ['project.port', { spaceId: 'app', port: null }],
    ['project.port', { spaceId: 'app', port: null, pageKey: '' }],
    ['project.port', { spaceId: 'app', port: null, pageKey: 3 }],
    ['project.port', { spaceId: 'app', port: '5173', pageKey: 'k' }],
    ['project.port', { spaceId: 'app', port: 1023, pageKey: 'k' }],
    ['project.port', { spaceId: 'app', port: 49152, pageKey: 'k' }],
    ['project.port', { spaceId: 'app', port: 5173.5, pageKey: 'k' }]
  ]
  for (const [name, input] of bad) {
    const answer = await r.worker.request(name as 'project.run', input as never)
    assert.deepEqual(answer, { ok: false, error: INVALID }, `${name} ${JSON.stringify(input)}`)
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
