// The stand-in's project side: jobs over time, each refusal, and what Take Control and power do.

import { afterEach, assert, test } from 'orca/testing'
import type { Project } from '../src/protocol.ts'
import { PROJECT_SCENARIOS } from './project-scenarios.ts'
import { SCENARIOS } from './scenarios.ts'
import { SIDEBAR_SCENARIOS } from './sidebar-scenarios.ts'
import { start, stopWorker } from './worker/rig.ts'

afterEach(stopWorker)

type Op = 'sync' | 'setup' | 'start' | 'stop' | 'cancel' | 'dismiss'

async function on(name: keyof typeof PROJECT_SCENARIOS) {
  const f = await start()
  assert.ok((await f.w.request('fixture.set', { name })).ok)
  const project = async (): Promise<Project> => (await f.state()).spaces[0]!.project!
  const ask = async (op: Op, workspaceId: string | null = null, spaceId = 'app') => {
    const answer = await f.w.request('project.run', { spaceId, op, workspaceId, pageKey: 'k' })
    return answer.ok ? 'ok' : answer.error.code
  }
  const port = async (value: number | null) => {
    const answer = await f.w.request('project.port', { spaceId: 'app', port: value, pageKey: 'k' })
    return answer.ok ? 'ok' : answer.error.code
  }
  const output = async () => {
    const answer = await f.w.request('project.output', { spaceId: 'app', pageKey: null })
    assert.ok(answer.ok)
    return answer.value.lines
  }
  const steps = async (ms: number) => f.clock.advance(ms)
  return { ...f, project, ask, port, output, steps }
}

test('the project scenarios are new names, each with its project on app', () => {
  for (const [name, snapshot] of Object.entries(PROJECT_SCENARIOS)) {
    assert.ok(!Object.hasOwn(SCENARIOS, name) && !Object.hasOwn(SIDEBAR_SCENARIOS, name), name)
    assert.deepEqual(snapshot.spaces.map((s) => [s.id, s.project !== null]), [['app', true]], name)
  }
})

test('a sync goes a step each 50 ms and ends with the copy', async () => {
  const f = await on('project-new')
  assert.equal(await f.ask('sync', 'ws-app'), 'ok')
  const seen: unknown[] = []
  for (let i = 0; i < 3; i++) {
    const { job } = await f.project()
    seen.push(job && [job.step, job.done, job.total])
    await f.steps(50)
  }
  assert.deepEqual(seen, [['checking', null, null], ['copying', 0, 412], ['copying', 206, 412]])
  const after = await f.project()
  assert.deepEqual([after.job, after.synced!.workspace, after.synced!.files], [null, { id: 'ws-app', name: 'app' }, 412])
  assert.equal(after.manifest!.kind, 'ok')
})

test('a setup ends ready with its server, and a server start ends with the address', async () => {
  const f = await on('project-synced')
  assert.equal(await f.ask('setup', 'ws-app'), 'ok')
  await f.steps(300)
  const ready = await f.project()
  assert.deepEqual([ready.ready, ready.server], [true, { state: 'running', url: 'http://localhost:5173' }])
  assert.equal(await f.ask('stop'), 'ok')
  assert.equal((await f.project()).server, null)
  assert.equal(await f.ask('start'), 'ok')
  assert.equal((await f.project()).job!.step, 'starting')
  await f.steps(50)
  assert.equal((await f.project()).server!.state, 'running')
})

test('a job told to fail leaves its failure and output, until Dismiss or the next run', async () => {
  const f = await on('project-synced')
  const trouble = { code: 'setup_failed' as const, message: 'Broke.', details: ['one'], output: ['line'] }
  await f.w.request('fixture.act', { do: 'job', stepMs: 10, trouble })
  assert.equal(await f.ask('setup', 'ws-app'), 'ok')
  await f.steps(100)
  const failed = await f.project()
  assert.deepEqual(failed.failure, { code: 'setup_failed', message: 'Broke.', details: ['one'], output: true })
  assert.deepEqual([failed.ready, await f.output()], [false, ['line']])
  assert.equal(await f.ask('dismiss'), 'ok')
  assert.deepEqual([(await f.project()).failure, await f.output()], [null, []])
})

test('cancel ends a job with nothing said, Take Control with human_in_control', async () => {
  const f = await on('project-synced')
  assert.equal(await f.ask('sync', 'ws-app'), 'ok')
  assert.equal(await f.ask('sync', 'ws-app'), 'space_busy')
  assert.equal(await f.ask('cancel'), 'ok')
  await f.steps(500)
  assert.deepEqual([(await f.project()).job, (await f.project()).failure], [null, null])
  assert.equal(await f.ask('sync', 'ws-app'), 'ok')
  await f.w.request('lease.take', { spaceId: 'app' })
  await f.steps(500)
  const taken = await f.project()
  assert.deepEqual([taken.job, taken.failure!.code], [null, 'human_in_control'])
  assert.equal(await f.ask('sync', 'ws-app'), 'human_in_control')
  assert.deepEqual([await f.ask('cancel'), await f.ask('stop'), await f.ask('dismiss'), await f.port(5173)], ['ok', 'ok', 'ok', 'ok'])
})

test('a workspace that is not the computer’s, or not local, and a request with no sense are refused', async () => {
  const f = await on('project-synced')
  assert.equal(await f.ask('sync', 'ws-docs'), 'invalid_input')
  assert.equal(await f.ask('sync'), 'invalid_input')
  assert.equal(await f.ask('stop', 'ws-app'), 'invalid_input')
  assert.equal(await f.ask('sync', 'ws-app', 'nope'), 'space_not_found')
  await f.w.request('fixture.set', { name: 'project-other-workspace' })
  assert.equal(await f.ask('sync', 'ws-nowhere'), 'no_local_workspace')
  assert.equal(await f.ask('setup', 'ws-app'), 'ok', 'the one synced there')
  await f.w.request('fixture.set', { name: 'project-other-workspace' })
  assert.equal(await f.ask('sync', 'ws-docs'), 'ok', 'the one in focus')
  await f.steps(500)
  assert.equal((await f.project()).synced!.workspace.name, 'docs')
})

test('the port: in range, not 6768, Docker only, and off after stop, restart or delete', async () => {
  const f = await on('project-synced')
  assert.deepEqual([await f.port(1023), await f.port(49152), await f.port(6768)], ['invalid_input', 'invalid_input', 'port_blocked'])
  for (const op of ['stop', 'restart'] as const) {
    assert.equal(await f.port(5173), 'ok')
    assert.equal((await f.project()).port, 5173)
    await f.w.request('space.run', { spaceId: 'app', op })
    assert.equal((await f.project()).port, null, op)
  }
  await f.w.request('fixture.set', { name: 'project-remote' })
  assert.equal(await f.port(5173), 'not_supported')
})

test('the project act lays fields over the project, and another scenario ends a running job', async () => {
  const f = await on('project-synced')
  await f.w.request('fixture.act', { do: 'project', spaceId: 'app', project: { ready: true, port: 3000 } })
  const laid = await f.project()
  assert.deepEqual([laid.ready, laid.port, laid.synced!.files], [true, 3000, 412])
  assert.equal(await f.ask('sync', 'ws-app'), 'ok')
  await f.w.request('fixture.set', { name: 'project-new' })
  await f.steps(500)
  assert.deepEqual([(await f.project()).job, (await f.project()).synced], [null, null])
})
