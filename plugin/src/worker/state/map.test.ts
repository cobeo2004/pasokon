import { assert, test } from 'orca/testing'
import type { Lease, SpaceStatus } from '../../protocol.ts'
import { mapSnapshot } from './map.ts'
import {
  askingLease,
  agentLease,
  daemonProject,
  daemonOrphan,
  daemonSnapshot,
  daemonSpace,
  humanLease,
  NOW
} from '../testing/wire.ts'

test('every daemon status maps to its contract status', () => {
  const snapshot = daemonSnapshot({
    spaces: [
      daemonSpace('running'),
      daemonSpace('suspended-idle', { status: { kind: 'suspended', why: 'idle' } }),
      daemonSpace('suspended-person', { status: { kind: 'suspended', why: 'person' } }),
      daemonSpace('stopped', { status: { kind: 'stopped' } }),
      daemonSpace('failed', { status: { kind: 'failed', message: 'It broke.' } })
    ]
  })
  const mapped = mapSnapshot(snapshot)
  assert.deepEqual(
    mapped.spaces.map((space) => space.status),
    [
      { kind: 'running' },
      { kind: 'suspended', why: 'idle' },
      { kind: 'suspended', why: 'person' },
      { kind: 'stopped' },
      { kind: 'failed', message: 'It broke.' }
    ]
  )
})

test('every busy op maps, and start of a suspended Space is resuming', () => {
  const ops: [string, SpaceStatus][] = [
    ['create', { kind: 'busy', op: 'creating' }],
    ['start', { kind: 'busy', op: 'starting' }],
    ['restart', { kind: 'busy', op: 'restarting' }],
    ['pause', { kind: 'busy', op: 'suspending' }],
    ['stop', { kind: 'busy', op: 'stopping' }],
    ['reset', { kind: 'busy', op: 'resetting' }],
    ['delete', { kind: 'busy', op: 'deleting' }]
  ]
  const snapshot = daemonSnapshot({
    spaces: ops.map(([op]) => daemonSpace(op, { status: { kind: 'busy', op, detail: null } }))
  })
  const mapped = mapSnapshot(snapshot)
  assert.deepEqual(
    mapped.spaces.map((space) => space.status),
    ops.map(([, status]) => status)
  )

  const suspended = mapSnapshot(
    daemonSnapshot({ spaces: [daemonSpace('s', { status: { kind: 'suspended', why: 'idle' } })] })
  )
  const resumed = mapSnapshot(
    daemonSnapshot({
      spaces: [daemonSpace('s', { status: { kind: 'busy', op: 'start', detail: null } })]
    }),
    suspended.spaces
  )
  assert.deepEqual(resumed.spaces[0]!.status, { kind: 'busy', op: 'resuming' })
})

test('create progress maps every phase and adds a floor percentage only with a fraction', () => {
  const phases: [string, string][] = [
    ['preparing', 'Getting ready'],
    ['pulling', 'Downloading the desktop'],
    ['creating', 'Creating'],
    ['booting', 'Starting the desktop'],
    ['waiting_for_services', 'Almost ready'],
    ['connecting', 'Almost ready'],
    ['ready', 'Ready']
  ]
  const snapshot = daemonSnapshot({
    spaces: phases.map(([phase]) =>
      daemonSpace(phase, {
        status: { kind: 'busy', op: 'create', detail: { phase, fraction: 0.4 } }
      })
    )
  })
  const mapped = mapSnapshot(snapshot)
  for (const [index, [, label]] of phases.entries()) {
    assert.deepEqual(mapped.spaces[index]!.status, {
      kind: 'busy',
      op: 'creating',
      detail: `${label} 40%`
    })
  }
  const noFraction = mapSnapshot(
    daemonSnapshot({
      spaces: [
        daemonSpace('a', {
          status: { kind: 'busy', op: 'create', detail: { phase: 'booting', fraction: null } }
        }),
        daemonSpace('b', {
          status: { kind: 'busy', op: 'create', detail: null }
        })
      ]
    })
  )
  assert.deepEqual(noFraction.spaces[0]!.status, {
    kind: 'busy',
    op: 'creating',
    detail: 'Starting the desktop'
  })
  assert.deepEqual(noFraction.spaces[1]!.status, { kind: 'busy', op: 'creating' })
  assert.equal('detail' in noFraction.spaces[1]!.status, false)
})

test('every lease shape is carried into the contract', () => {
  const leases: Lease[] = [
    agentLease({ epoch: 3, agent: { label: 'Codex', lastActionAt: NOW + 5 } }),
    agentLease({ epoch: 4, agent: null }),
    askingLease({ epoch: 5, reason: 'Sign in', requestedAt: NOW + 1, expiresAt: NOW + 2 }),
    humanLease({ epoch: 6, since: NOW + 3, request: { agentLabel: 'Claude', reason: 'Help', waiting: true } }),
    humanLease({ epoch: 7, since: NOW + 4, request: { agentLabel: 'Claude', reason: 'Help', waiting: false } }),
    humanLease({ epoch: 8, since: NOW + 5, request: null })
  ]
  const mapped = mapSnapshot(
    daemonSnapshot({
      spaces: leases.map((lease, index) => daemonSpace(`s${index}`, { lease }))
    })
  )
  assert.deepEqual(
    mapped.spaces.map((space) => space.lease),
    leases
  )
})

test('orphans, can flags, workspaces, running and backendError map', () => {
  const snapshot = daemonSnapshot({
    spaces: [
      daemonSpace('a', {
        name: 'App',
        backend: 'docker',
        guest: 'linux',
        workspace: { id: 'ws1', name: 'Work' },
        removedWorkspace: 'Old',
        lastActiveAt: NOW + 50
      })
    ],
    orphans: [
      daemonOrphan('r1', { power: 'running', createdAt: NOW }),
      daemonOrphan('r2', { name: 'second', power: 'paused', createdAt: null }),
      daemonOrphan('r3', { power: 'stopped' })
    ],
    running: 2,
    maxRunning: 4,
    backendError: 'Docker is not answering.'
  })
  const mapped = mapSnapshot(snapshot)
  const space = mapped.spaces[0]!
  assert.deepEqual(space.workspace, { id: 'ws1', name: 'Work' })
  assert.equal(space.removedWorkspace, 'Old')
  assert.equal(space.lastActiveAt, NOW + 50)
  assert.deepEqual(space.can, {
    teleport: false,
    clipboard: true,
    externalViewer: true,
    reset: true,
    suspend: true
  })
  assert.equal('memoryMb' in space, false)
  assert.deepEqual(mapped.running, { count: 2, max: 4 })
  assert.equal(mapped.backendError, 'Docker is not answering.')
  assert.deepEqual(mapped.orphans, [
    {
      runtimeId: 'r1',
      backend: 'docker',
      label: 'left-r1',
      createdAt: NOW,
      running: true,
      workspaceName: null
    },
    {
      runtimeId: 'r2',
      backend: 'docker',
      label: 'second',
      createdAt: null,
      running: false,
      workspaceName: null
    },
    {
      runtimeId: 'r3',
      backend: 'docker',
      label: 'left-r3',
      createdAt: NOW - 1000,
      running: false,
      workspaceName: null
    }
  ])
})

test('can flags follow the backend: remote cannot teleport, view outside, reset or suspend', () => {
  const mapped = mapSnapshot(
    daemonSnapshot({
      spaces: [
        daemonSpace('docker', { backend: 'docker' }),
        daemonSpace('remote', { backend: 'remote' })
      ]
    })
  )
  assert.equal(mapped.spaces[0]!.backend, 'docker')
  assert.deepEqual(mapped.spaces[0]!.can, {
    teleport: false,
    clipboard: true,
    externalViewer: true,
    reset: true,
    suspend: true
  })
  assert.equal(mapped.spaces[1]!.backend, 'remote')
  assert.deepEqual(mapped.spaces[1]!.can, {
    teleport: false,
    clipboard: true,
    externalViewer: false,
    reset: false,
    suspend: false
  })
})

test('every Space maps with project null until the worker learns it', () => {
  const mapped = mapSnapshot(
    daemonSnapshot({
      spaces: [
        daemonSpace('docker', { backend: 'docker' }),
        daemonSpace('remote', { backend: 'remote' })
      ]
    })
  )
  assert.deepEqual(mapped.spaces.map((space) => space.project), [null, null])
})

test('a full project maps field by field with port from hostPort', () => {
  const project = {
    synced: { workspace: { id: 'ws', name: 'Work' }, at: NOW, files: 12, bytes: 3456 },
    manifest: { kind: 'ok', previewPort: 5173, start: true },
    job: { step: 'copying', by: 'agent', startedAt: NOW + 1, done: 3, total: 9 },
    ready: true,
    server: { state: 'running', url: 'http://localhost:5173' },
    failure: { code: 'setup_failed', message: 'Broke.', details: ['one'], output: true },
    extra: 'dropped'
  }
  const mapped = mapSnapshot(
    daemonSnapshot({
      spaces: [daemonSpace('s', { project: project as never, hostPort: 6000 })]
    })
  )
  const out = mapped.spaces[0]!.project!
  assert.deepEqual(out, {
    synced: project.synced,
    manifest: project.manifest,
    job: project.job,
    ready: true,
    server: project.server,
    failure: project.failure,
    port: 6000
  })
  assert.notEqual(out, project)
  assert.equal('extra' in out, false)
})

test('no project is null, and a project without hostPort has port null', () => {
  const mapped = mapSnapshot(
    daemonSnapshot({
      spaces: [
        daemonSpace('none'),
        daemonSpace('null', { project: null, hostPort: 5173 }),
        daemonSpace('bare', { project: daemonProject() })
      ]
    })
  )
  assert.equal(mapped.spaces[0]!.project, null)
  assert.equal(mapped.spaces[1]!.project, null)
  assert.deepEqual(mapped.spaces[2]!.project, {
    synced: null,
    manifest: null,
    job: null,
    ready: false,
    server: null,
    failure: null,
    port: null
  })
})

test('unknown job step, failure code and manifest kind map to their fallbacks', () => {
  const mapped = mapSnapshot(
    daemonSnapshot({
      spaces: [
        daemonSpace('s', {
          project: daemonProject({
            manifest: { kind: 'strange' },
            job: { step: 'flying', by: 'person', startedAt: NOW, done: null, total: null },
            failure: { code: 'not_a_code', message: 'Kept message.', details: [], output: false }
          })
        })
      ]
    })
  )
  const project = mapped.spaces[0]!.project!
  assert.equal(project.manifest, null)
  assert.deepEqual(project.job, {
    step: 'checking',
    by: 'person',
    startedAt: NOW,
    done: null,
    total: null
  })
  assert.deepEqual(project.failure, {
    code: 'backend_failed',
    message: 'Kept message.',
    details: [],
    output: false
  })
})

test('numbers that are not finite whole numbers become null or 0', () => {
  for (const bad of [NaN, Infinity, -Infinity, 1.5, -5, '3', null] as unknown[]) {
    const mapped = mapSnapshot(
      daemonSnapshot({
        spaces: [
          daemonSpace('s', {
            project: {
              synced: {
                workspace: { id: 'ws', name: 'Work' },
                at: bad as number,
                files: bad as number,
                bytes: bad as number
              },
              manifest: { kind: 'ok', previewPort: bad as number, start: false },
              job: {
                step: 'copying',
                by: 'person',
                startedAt: bad as number,
                done: bad as number,
                total: bad as number
              },
              ready: false,
              server: null,
              failure: null
            },
            hostPort: bad as number
          })
        ]
      })
    )
    const project = mapped.spaces[0]!.project!
    assert.equal(project.port, null, String(bad))
    assert.deepEqual(
      project.synced,
      { workspace: { id: 'ws', name: 'Work' }, at: 0, files: 0, bytes: 0 },
      String(bad)
    )
    assert.deepEqual(project.manifest, { kind: 'ok', previewPort: null, start: false }, String(bad))
    assert.deepEqual(
      project.job,
      { step: 'copying', by: 'person', startedAt: 0, done: null, total: null },
      String(bad)
    )
  }
})
