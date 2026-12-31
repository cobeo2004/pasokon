import { afterEach, assert, test } from 'orca/testing'
import { realFiles } from '../deps.ts'
import { MISSING_RETRY_MS } from '../sidecar/supervisor.ts'
import { createFakeDaemon } from '../testing/fake-daemon.ts'
import { createFakeSpawner, type FakeBehavior } from '../testing/fake-spawn.ts'
import { startWorker, stopRig, until, waitHealth, type Rig } from '../testing/rig.ts'
import { daemonSnapshot, daemonSpace } from '../testing/wire.ts'
import {
  MISSING_DETAIL,
  SIDECAR_NOT_STARTED_DETAIL,
  SIDECAR_STOPPED_DETAIL
} from './health.ts'

let rig: Rig | null = null
afterEach(async () => {
  await stopRig(rig)
  rig = null
})

test('when the daemon goes away the last Spaces stay and health is blocked', async () => {
  const daemon = await createFakeDaemon({
    snapshot: daemonSnapshot({
      spaces: [daemonSpace('app', { name: 'App' }), daemonSpace('docs', { name: 'Docs' })],
      running: 2
    })
  })
  const r = await startWorker({ daemon })
  rig = r
  const before = await waitHealth(r, 'ok')
  assert.deepEqual(before.spaces.map((space) => space.name), ['App', 'Docs'])

  r.spawner.children[0]!.child.close(1)
  const after = await until(
    () => r.worker.request('state.get'),
    (snapshot) => snapshot.health.state === 'blocked'
  )
  assert.deepEqual(after.spaces, before.spaces)
  assert.deepEqual(after.orphans, before.orphans)
  assert.deepEqual(after.running, before.running)
  const sidecar = after.health.checks.find((check) => check.id === 'sidecar')!
  assert.equal(sidecar.status, 'failed')
  assert.equal(sidecar.detail, SIDECAR_STOPPED_DETAIL)
})

test('a failed path check shows but never blocks health', async () => {
  const daemon = await createFakeDaemon()
  const spawner = createFakeSpawner({
    ready: () => ({ port: daemon.port, token: daemon.token }),
    pathResult: { output: '', code: 1, hang: false }
  })
  const r = await startWorker({ daemon, spawner })
  rig = r
  const snapshot = await waitHealth(r, 'ok')
  const path = snapshot.health.checks.find((check) => check.id === 'path')!
  assert.equal(path.status, 'failed')
  assert.equal(path.detail, "Agents can't find the pasokon command in their terminals.")
  assert.equal(path.fix, null)
  assert.equal(snapshot.health.state, 'ok')
})

test('a snapshot with a Docker error on the first snapshot blocks health and shows the detail', async () => {
  const daemon = await createFakeDaemon({
    snapshot: daemonSnapshot({ backendError: 'Docker is not answering.' })
  })
  const r = await startWorker({ daemon })
  rig = r
  const snapshot = await waitHealth(r, 'blocked')
  const docker = snapshot.health.checks.find((check) => check.id === 'docker')!
  assert.equal(docker.status, 'failed')
  assert.equal(docker.detail, 'Docker is not answering.')
  assert.equal(snapshot.spaces.length, 0)
})

async function failedStart(behavior: FakeBehavior, advance = 0): Promise<void> {
  const daemon = await createFakeDaemon()
  const spawner = createFakeSpawner({
    ready: () => ({ port: daemon.port, token: daemon.token }),
    behavior
  })
  const r = await startWorker({ daemon, spawner })
  rig = r
  if (advance > 0) await r.clock.advance(advance)
  const blocked = await until(
    () => r.worker.request('state.get'),
    (snapshot) =>
      snapshot.health.checks.find((check) => check.id === 'sidecar')?.detail ===
      SIDECAR_NOT_STARTED_DETAIL
  )
  assert.equal(blocked.health.state, 'blocked')
  spawner.behavior = { kind: 'ready' }
  await r.clock.advance(1000)
  await waitHealth(r, 'ok')
  await stopRig(r)
  rig = null
}

test('every failed first start shows the did-not-start sentence, blocks health, then a good start is ok', async () => {
  await failedStart({
    kind: 'exitBeforeLine',
    stderr: 'usage: pasokon daemon --stdio-parent\n'
  })
  await failedStart({ kind: 'brokenLine' })
  await failedStart({ kind: 'badPort' })
  await failedStart({ kind: 'badToken' })
  await failedStart({ kind: 'silent' }, 60_000)
})

test('a spawn that throws shows the did-not-start sentence and blocks health', async () => {
  const daemon = await createFakeDaemon()
  const spawner = createFakeSpawner({
    ready: () => ({ port: daemon.port, token: daemon.token })
  })
  const original = spawner.spawn
  let spawnThrows = true
  spawner.spawn = (path, args, options) => {
    if (spawnThrows && args[0] === 'daemon' && args[1] === '--stdio-parent') {
      throw new Error('spawn failed')
    }
    return original(path, args, options)
  }
  const r = await startWorker({ daemon, spawner })
  rig = r
  const blocked = await until(
    () => r.worker.request('state.get'),
    (snapshot) =>
      snapshot.health.checks.find((check) => check.id === 'sidecar')?.detail ===
      SIDECAR_NOT_STARTED_DETAIL
  )
  assert.equal(blocked.health.state, 'blocked')
  spawnThrows = false
  await r.clock.advance(1000)
  await waitHealth(r, 'ok')
})

test('missing then a binary that crashes shows the did-not-start sentence, then ready is ok', async () => {
  const daemon = await createFakeDaemon()
  const spawner = createFakeSpawner({
    ready: () => ({ port: daemon.port, token: daemon.token }),
    behavior: { kind: 'exitBeforeLine', stderr: 'usage\n' }
  })
  let installed = false
  const files = {
    ...realFiles,
    isExecutableFile: (path: string) =>
      installed && path === '/usr/local/bin/pasokon'
  }
  const r = await startWorker({ daemon, spawner, files })
  rig = r
  const missing = await until(
    () => r.worker.request('state.get'),
    (snapshot) =>
      snapshot.health.checks.find((check) => check.id === 'sidecar')?.detail === MISSING_DETAIL
  )
  assert.equal(missing.health.state, 'blocked')
  installed = true
  await r.clock.advance(MISSING_RETRY_MS)
  const crashed = await until(
    () => r.worker.request('state.get'),
    (snapshot) =>
      snapshot.health.checks.find((check) => check.id === 'sidecar')?.detail ===
      SIDECAR_NOT_STARTED_DETAIL
  )
  assert.equal(crashed.health.state, 'blocked')
  spawner.behavior = { kind: 'ready' }
  await r.clock.advance(1000)
  await waitHealth(r, 'ok')
})

test('ready:false still shows the daemon own message and blocks health', async () => {
  const daemon = await createFakeDaemon()
  const spawner = createFakeSpawner({
    ready: () => ({ port: daemon.port, token: daemon.token }),
    behavior: { kind: 'readyFalse', message: 'Another pasokon service is already running.' }
  })
  const r = await startWorker({ daemon, spawner })
  rig = r
  const blocked = await until(
    () => r.worker.request('state.get'),
    (snapshot) =>
      snapshot.health.checks.find((check) => check.id === 'sidecar')?.detail ===
      'Another pasokon service is already running.'
  )
  assert.equal(blocked.health.state, 'blocked')
  spawner.behavior = { kind: 'ready' }
  await r.clock.advance(1000)
  await waitHealth(r, 'ok')
})
