import { afterEach, assert, test } from 'orca/testing'
import { createFakeDaemon } from '../testing/fake-daemon.ts'
import { createFakeSpawner } from '../testing/fake-spawn.ts'
import { startWorker, stopRig, until, waitHealth, type Rig } from '../testing/rig.ts'
import { daemonSnapshot, daemonSpace } from '../testing/wire.ts'
import { SIDECAR_STOPPED_DETAIL } from './health.ts'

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
