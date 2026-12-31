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
      id: 'identity:local',
      kind: 'worktree',
      name: 'local',
      project: 'Local',
      projectId: 'p1',
      path: '/Users/me/local',
      branch: null,
      hostId: null
    },
    {
      id: 'identity:ssh',
      kind: 'worktree',
      name: 'remote',
      project: 'Remote',
      projectId: 'p2',
      path: '/home/me/remote',
      branch: null,
      hostId: 'ssh:box'
    },
    {
      id: 'folder:fold',
      kind: 'folder',
      name: 'fold',
      project: null,
      projectId: null,
      path: '/Users/me/fold',
      branch: null,
      hostId: null
    }
  ],
  truncated: false
}

const launch = (over: Record<string, unknown> = {}) => ({
  agent: 'claude',
  workspaceId: 'identity:local',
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

async function start(
  spaces = [daemonSpace('space-1', { workspace: { id: 'identity:local', name: 'local' } })],
  workspaceList: unknown = WORKSPACES
) {
  const daemon = await createFakeDaemon({ snapshot: daemonSnapshot({ spaces }) })
  const r = await startWorker({ daemon, workspaceList })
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
    daemonSpace('space-2', { workspace: { id: 'identity:ssh', name: 'remote' } })
  ])
  const unchanged = await remote.worker.hooks.fire(
    'agent.launch.before',
    launch({ workspaceId: 'identity:ssh' })
  )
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

test('a worktree listed as identity:... matches its raw project::path launch, and a folder matches its id', async () => {
  const list = {
    workspaces: [
      {
        id: 'identity:abc',
        kind: 'worktree',
        name: 'one',
        project: 'One',
        projectId: 'p1',
        path: '/w/one',
        branch: null,
        hostId: null
      },
      {
        id: 'folder:fold',
        kind: 'folder',
        name: 'fold',
        project: null,
        projectId: null,
        path: '/w/fold',
        branch: null,
        hostId: null
      }
    ],
    truncated: false
  }
  const r = await start(
    [
      daemonSpace('space-abc', { workspace: { id: 'identity:abc', name: 'one' } }),
      daemonSpace('space-fold', { workspace: { id: 'folder:fold', name: 'fold' } })
    ],
    list
  )
  const worktree = await r.worker.hooks.fire(
    'agent.launch.before',
    launch({ workspaceId: 'p1::/w/one' })
  )
  assert.equal(worktree.kind, 'continue')
  if (worktree.kind === 'continue') {
    assert.equal(worktree.event.command, 'claude --interactive')
    assert.deepEqual(worktree.event.env, {
      KEEP: 'yes',
      PASOKON_SPACE_ID: 'space-abc',
      PASOKON_AGENT_LABEL: 'claude'
    })
  }
  const folder = await r.worker.hooks.fire(
    'agent.launch.before',
    launch({ workspaceId: 'folder:fold', workspaceKind: 'folder' })
  )
  assert.equal(folder.kind, 'continue')
  if (folder.kind === 'continue') {
    assert.deepEqual(folder.event.env, {
      KEEP: 'yes',
      PASOKON_SPACE_ID: 'space-fold',
      PASOKON_AGENT_LABEL: 'claude'
    })
  }
})

test('a wrong project or path, duplicate matches, an ssh row or an id without :: leave the launch unchanged', async () => {
  const rows = {
    workspaces: [
      {
        id: 'identity:abc',
        kind: 'worktree',
        name: 'one',
        project: null,
        projectId: 'p1',
        path: '/w/one',
        branch: null,
        hostId: null
      },
      {
        id: 'identity:dup1',
        kind: 'worktree',
        name: 'dup1',
        project: null,
        projectId: 'p1',
        path: '/w/dup',
        branch: null,
        hostId: null
      },
      {
        id: 'identity:dup2',
        kind: 'worktree',
        name: 'dup2',
        project: null,
        projectId: 'p1',
        path: '/w/dup',
        branch: null,
        hostId: null
      },
      {
        id: 'identity:ssh',
        kind: 'worktree',
        name: 'ssh',
        project: null,
        projectId: 'p3',
        path: '/w/ssh',
        branch: null,
        hostId: 'ssh:box'
      }
    ],
    truncated: false
  }
  const r = await start(
    [
      daemonSpace('space-abc', { workspace: { id: 'identity:abc', name: 'one' } }),
      daemonSpace('space-dup1', { workspace: { id: 'identity:dup1', name: 'dup1' } }),
      daemonSpace('space-dup2', { workspace: { id: 'identity:dup2', name: 'dup2' } }),
      daemonSpace('space-ssh', { workspace: { id: 'identity:ssh', name: 'ssh' } })
    ],
    rows
  )
  for (const workspaceId of [
    'p2::/w/one',
    'p1::/w/other',
    'p1::/w/dup',
    'p3::/w/ssh',
    'identity:ssh',
    'identity:missing'
  ]) {
    const decision = await r.worker.hooks.fire(
      'agent.launch.before',
      launch({ workspaceId })
    )
    assert.equal(decision.kind, 'continue', workspaceId)
    if (decision.kind === 'continue') {
      assert.deepEqual(decision.event.env, { KEEP: 'yes' }, workspaceId)
      assert.equal(decision.event.command, 'claude --interactive', workspaceId)
    }
  }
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
    findLocalForLaunch: (id: string) =>
      id === 'identity:local'
        ? {
            id: 'identity:local',
            name: 'local',
            path: '/Users/me/local',
            hostId: null,
            projectId: 'p1',
            local: true
          }
        : null
  } as unknown as Workspaces
  registerLaunchHook(orca, {
    workspaces,
    spaces: () => [
      {
        id: 'space-1',
        workspace: { id: 'identity:local', name: 'local' }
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
    findLocalForLaunch: () => {
      throw new Error('broken')
    }
  } as unknown as Workspaces
  registerLaunchHook(orca, { workspaces, spaces: () => [] })
  const next = () => {
    throw new Error('next should not be called')
  }
  assert.equal(handler!(launch() as never, next as never), undefined)
})
