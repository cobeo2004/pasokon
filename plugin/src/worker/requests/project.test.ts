import { afterEach, assert, test } from 'orca/testing'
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
  const ops = ['sync', 'setup', 'start', 'stop', 'cancel', 'dismiss'] as const
  const cases: [string, unknown][] = [
    ...ops.map((op): [string, unknown] => ['project.run', { spaceId: 'app', op, workspaceId: null }]),
    ['project.run', { spaceId: 'app', op: 'sync', workspaceId: 'ws-1' }],
    ['project.output', { spaceId: 'app' }],
    ['project.port', { spaceId: 'app', port: null }],
    ['project.port', { spaceId: 'app', port: 1024 }],
    ['project.port', { spaceId: 'app', port: 49151 }]
  ]
  for (const [name, input] of cases) {
    const answer = await r.worker.request(name as 'project.run', input as never)
    assert.deepEqual(answer, { ok: false, error: NOT_YET }, `${name} ${JSON.stringify(input)}`)
  }
  assert.equal(r.requests().length, before)
})

test('the project requests check their input strictly', async () => {
  const r = await start()
  const bad: [string, unknown][] = [
    ['project.run', null],
    ['project.run', []],
    ['project.run', {}],
    ['project.run', { spaceId: '', op: 'sync', workspaceId: null }],
    ['project.run', { spaceId: 'app', op: 'build', workspaceId: null }],
    ['project.run', { spaceId: 'app', op: 'sync' }],
    ['project.run', { spaceId: 'app', op: 'sync', workspaceId: '' }],
    ['project.run', { spaceId: 'app', op: 'sync', workspaceId: 3 }],
    ['project.output', null],
    ['project.output', {}],
    ['project.output', { spaceId: '' }],
    ['project.output', { spaceId: 3 }],
    ['project.port', null],
    ['project.port', {}],
    ['project.port', { spaceId: 'app' }],
    ['project.port', { spaceId: 'app', port: '5173' }],
    ['project.port', { spaceId: 'app', port: 1023 }],
    ['project.port', { spaceId: 'app', port: 49152 }],
    ['project.port', { spaceId: 'app', port: 5173.5 }]
  ]
  for (const [name, input] of bad) {
    const answer = await r.worker.request(name as 'project.run', input as never)
    assert.deepEqual(answer, { ok: false, error: INVALID }, `${name} ${JSON.stringify(input)}`)
  }
})
