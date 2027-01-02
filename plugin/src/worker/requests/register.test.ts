import { afterEach, assert, test } from 'orca/testing'
import type { PluginRequests } from 'orca'
import { PAGE_KEY_SECRET } from '../../protocol.ts'
import { errorText } from '../../ui/core/result.ts'
import { realFiles } from '../deps.ts'
import { createFakeDaemon } from '../testing/fake-daemon.ts'
import { startWorker, stopRig, until, waitHealth, type Rig } from '../testing/rig.ts'
import { daemonSnapshot, daemonSpace } from '../testing/wire.ts'

type ContractKey = Exclude<keyof PluginRequests, `fixture.${string}`>

const EVERY: Record<ContractKey, unknown> = {
  'state.get': undefined,
  'setup.recheck': undefined,
  'setup.run': { check: 'image' },
  'setup.copyCommand': { check: 'sidecar' },
  'space.create': { name: 'n', workspaceId: null, source: { kind: 'docker' } },
  'space.run': { spaceId: 'app', op: 'keep' },
  'space.logs': { spaceId: 'app' },
  'orphan.run': { runtimeId: 'r1', op: 'stop' },
  'lease.take': { spaceId: 'app' },
  'lease.handBack': { spaceId: 'app', epoch: 1, note: 'note' },
  'viewer.open': { spaceId: 'app', profile: 'panel', codecs: ['jpeg'], takeOver: true },
  'viewer.setProfile': { viewerId: 'v', profile: 'tab' },
  'viewer.heartbeat': { viewerId: null, lastSeq: 0, needKey: false },
  'viewer.close': { viewerId: 'v' },
  'viewer.input': { viewerId: 'v', epoch: 1, events: [] },
  'tab.open': { spaceId: 'app' },
  'external.prepare': { spaceId: 'app' },
  'clipboard.send': { spaceId: 'app' },
  'clipboard.fetch': { spaceId: 'app' },
  'teleport.apps': { spaceId: 'app' },
  'teleport.plan': { spaceId: 'app', appId: 'browser' },
  'teleport.run': { spaceId: 'app', planId: 'p', include: [] },
  'project.run': { spaceId: 'app', op: 'sync', workspaceId: 'ws', pageKey: 'k' },
  'project.output': { spaceId: 'app' },
  'project.port': { spaceId: 'app', port: null, pageKey: 'k' },
  'credential.list': { pageKey: 'k' },
  'credential.save': { id: null, draft: {}, secretsId: null, pageKey: 'k' },
  'credential.delete': { id: 'c1', pageKey: 'k' },
  'credential.answer': { approvalId: 'a1', answer: 'once', pageKey: 'k' },
  'credential.revoke': undefined,
  'credential.leftOver': { workspaceId: 'ws', op: 'keep', pageKey: 'k' }
}

let rig: Rig | null = null
afterEach(async () => {
  await stopRig(rig)
  rig = null
})

test('every request of the contract is answered, and no fixture request is required', async () => {
  const daemon = await createFakeDaemon({
    snapshot: daemonSnapshot({ spaces: [daemonSpace('app')] })
  })
  const r = await startWorker({ daemon })
  rig = r
  await waitHealth(r)
  for (const [name, input] of Object.entries(EVERY) as [ContractKey, unknown][]) {
    const answer = await r.worker.request(name as 'state.get', input as never)
    assert.ok(answer !== undefined, name)
    if (name === 'viewer.heartbeat') {
      assert.deepEqual(Object.keys(answer as object).sort(), ['rev', 'viewer'])
    } else if (name === 'state.get') {
      assert.equal(typeof (answer as { protocol?: unknown }).protocol, 'number')
    } else {
      assert.equal(typeof (answer as unknown as { ok?: unknown }).ok, 'boolean', name)
    }
  }
})

test('a handler that throws answers backend_failed and logs only the request name', async () => {
  const files = {
    ...realFiles,
    isExecutableFile: (path: string) =>
      path === '/usr/local/bin/pasokon' || realFiles.isExecutableFile(path),
    lstat: () => {
      throw new Error('SECRET-PATH /Users/me/private')
    }
  }
  const workspaceList = {
    workspaces: [
      {
        id: 'ws',
        kind: 'worktree',
        name: 'ws',
        project: null,
        projectId: null,
        path: '/Users/me/private/ws',
        branch: null,
        hostId: null
      }
    ],
    truncated: false
  }
  const daemon = await createFakeDaemon({
    snapshot: daemonSnapshot({
      spaces: [daemonSpace('s1', { workspace: { id: 'ws', name: 'ws' } })]
    })
  })
  const r = await startWorker({ daemon, files, workspaceList })
  rig = r
  await waitHealth(r)
  const answer = await r.worker.request('tab.open', { spaceId: 's1' })
  assert.deepEqual(answer, {
    ok: false,
    error: { code: 'backend_failed', message: errorText('backend_failed') }
  })
  assert.deepEqual(r.worker.logs, ['request tab.open failed'])
})

test('requests that need the daemon answer not_ready at once and send nothing', async () => {
  const r = await startWorker({ spawnBehavior: { kind: 'silent' } })
  rig = r
  await until(
    () => r.host.data().secrets[PAGE_KEY_SECRET],
    (value) => typeof value === 'string'
  )
  const cases: [ContractKey, unknown][] = [
    ['space.create', { name: 'n', workspaceId: null, source: { kind: 'docker' } }],
    ['space.run', { spaceId: 'app', op: 'start' }],
    ['orphan.run', { runtimeId: 'r1', op: 'stop' }],
    ['lease.take', { spaceId: 'app' }],
    ['lease.handBack', { spaceId: 'app', epoch: 1, note: '' }],
    ['project.run', { spaceId: 'app', op: 'stop', workspaceId: null }],
    ['project.output', { spaceId: 'app' }],
    ['project.port', { spaceId: 'app', port: null }],
    ['tab.open', { spaceId: 'app' }]
  ]
  for (const [name, input] of cases) {
    const answer = await r.worker.request(name as 'space.run', input as never)
    assert.deepEqual(answer, {
      ok: false,
      error: { code: 'not_ready', message: errorText('not_ready') }
    }, name)
  }
  assert.equal(r.requests().length, 0)
  const snapshot = await r.worker.request('state.get')
  assert.equal(snapshot.health.state, 'checking')
})
