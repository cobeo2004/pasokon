import { afterEach, assert, test } from 'orca/testing'
import type { OrcaWorkerApi } from 'orca/worker'
import { createFakeDaemon } from './testing/fake-daemon.ts'
import { startWorker, stopRig, until, waitHealth, type Rig } from './testing/rig.ts'
import { daemonSnapshot, daemonSpace } from './testing/wire.ts'
import { registerLaunchHook } from './launch-hook.ts'
import type { Workspaces } from './workspaces/list.ts'

const WORKSPACES = {
  workspaces: [
    {
      id: 'ws-local',
      kind: 'worktree',
      name: 'local',
      project: null,
      projectId: null,
      path: '/Users/me/local',
      branch: null,
      hostId: null
    },
    {
      id: 'ws-ssh',
      kind: 'worktree',
      name: 'remote',
      project: null,
      projectId: null,
      path: '/home/me/remote',
      branch: null,
      hostId: 'ssh:box'
    }
  ],
  truncated: false
}

const launch = (over: Record<string, unknown> = {}) => ({
  agent: 'claude',
  workspaceId: 'ws-local',
  workspaceKind: 'worktree' as const,
  command: 'claude --interactive',
  env: { KEEP: 'yes' },
  ...over
})

let rig: Rig | null = null
afterEach(async () => {
  await stopRig(rig)
  rig = null
})

async function start(spaces = [daemonSpace('space-1', { workspace: { id: 'ws-local', name: 'local' } })]) {
  const daemon = await createFakeDaemon({ snapshot: daemonSnapshot({ spaces }) })
  const r = await startWorker({ daemon, workspaceList: WORKSPACES })
  rig = r
  await waitHealth(r)
  return r
}

test('a local workspace with a Space gets both variables and the command stays the same', async () => {
  const r = await start()
  const decision = await r.worker.hooks.fire('agent.launch.before', launch())
  assert.equal(decision.kind, 'continue')
  if (decision.kind === 'continue') {
    assert.equal(decision.event.command, 'claude --interactive')
    assert.deepEqual(decision.event.env, {
      KEEP: 'yes',
      PASOKON_SPACE_ID: 'space-1',
      PASOKON_AGENT_LABEL: 'claude'
    })
  }
})

test('no Space, a remote workspace and a null workspace id leave the launch unchanged', async () => {
  const none = await start([])
  const decision = await none.worker.hooks.fire('agent.launch.before', launch())
  assert.equal(decision.kind, 'continue')
  if (decision.kind === 'continue') assert.deepEqual(decision.event.env, { KEEP: 'yes' })
  await stopRig(rig)
  rig = null

  const remote = await start([
    daemonSpace('space-2', { workspace: { id: 'ws-ssh', name: 'remote' } })
  ])
  const unchanged = await remote.worker.hooks.fire('agent.launch.before', launch({ workspaceId: 'ws-ssh' }))
  assert.equal(unchanged.kind, 'continue')
  if (unchanged.kind === 'continue') {
    assert.deepEqual(unchanged.event.env, { KEEP: 'yes' })
    assert.equal(unchanged.event.command, 'claude --interactive')
  }
  const nullId = await remote.worker.hooks.fire(
    'agent.launch.before',
    launch({ workspaceId: null, workspaceKind: null })
  )
  assert.equal(nullId.kind, 'continue')
  if (nullId.kind === 'continue') assert.deepEqual(nullId.event.env, { KEEP: 'yes' })
})

test('a 64-character label is passed through', async () => {
  const r = await start()
  const full = await r.worker.hooks.fire(
    'agent.launch.before',
    launch({ agent: 'a'.repeat(64) })
  )
  assert.equal(full.kind, 'continue')
  if (full.kind === 'continue') {
    assert.equal(full.event.env.PASOKON_AGENT_LABEL, 'a'.repeat(64))
  }
})

test('a long or control-filled label is cleaned before it becomes PASOKON_AGENT_LABEL', () => {
  let handler: ((event: never, next: (event: unknown) => unknown) => unknown) | null = null
  const orca = {
    hooks: {
      on: (_name: string, next: (event: never, next: (event: unknown) => unknown) => unknown) => {
        handler = next
        return { dispose() {} }
      }
    }
  } as unknown as OrcaWorkerApi
  const workspaces = {
    findLocal: (id: string) =>
      id === 'ws-local' ? { id: 'ws-local', name: 'local', path: '/Users/me/local', hostId: null, local: true } : null
  } as unknown as Workspaces
  registerLaunchHook(orca, {
    workspaces,
    spaces: () => [
      {
        id: 'space-1',
        workspace: { id: 'ws-local', name: 'local' }
      } as never
    ]
  })
  const next = (event: unknown) => ({ kind: 'continue', event })
  const long = handler!(launch({ agent: 'a'.repeat(100) }) as never, next as never) as {
    event: { env: Record<string, string>; command: string }
  }
  assert.equal(long.event.env.PASOKON_AGENT_LABEL, 'a'.repeat(80))
  const messy = handler!(launch({ agent: 'cl\u0001au\u0007de' }) as never, next as never) as {
    event: { env: Record<string, string> }
  }
  assert.equal(messy.event.env.PASOKON_AGENT_LABEL, 'claude')
  const empty = handler!(launch({ agent: '\u0001' }) as never, next as never)
  assert.equal(empty, undefined)
  const unchanged = handler!(launch({ agent: 'clean' }) as never, next as never) as {
    event: { command: string }
  }
  assert.equal(unchanged.event.command, 'claude --interactive')
})

test('with the daemon gone the cached workspace and last Space still apply', async () => {
  const r = await start()
  r.spawner.children[0]!.child.close(1)
  await until(
    () => r.worker.request('state.get'),
    (snapshot) => snapshot.health.state === 'blocked'
  )
  const decision = await r.worker.hooks.fire('agent.launch.before', launch())
  assert.equal(decision.kind, 'continue')
  if (decision.kind === 'continue') {
    assert.equal(decision.event.env.PASOKON_SPACE_ID, 'space-1')
    assert.equal(decision.event.command, 'claude --interactive')
  }
})

test('a lookup that throws returns nothing', () => {
  let handler: ((event: never, next: never) => unknown) | null = null
  const orca = {
    hooks: {
      on: (_name: string, next: (event: never, next: never) => unknown) => {
        handler = next
        return { dispose() {} }
      }
    }
  } as unknown as OrcaWorkerApi
  const workspaces = {
    findLocal: () => {
      throw new Error('broken')
    }
  } as unknown as Workspaces
  registerLaunchHook(orca, { workspaces, spaces: () => [] })
  const next = () => {
    throw new Error('next should not be called')
  }
  assert.equal(handler!(launch() as never, next as never), undefined)
})
