import { afterEach, assert, test } from 'orca/testing'
import { realFiles } from '../deps.ts'
import { errorText } from '../../ui/core/result.ts'
import { MISSING_DETAIL, MISSING_FIX } from '../state/health.ts'
import { createFakeDaemon, type FakeDaemon } from '../testing/fake-daemon.ts'
import { startWorker, stopRig, until, waitHealth, type Rig } from '../testing/rig.ts'
import { daemonSnapshot } from '../testing/wire.ts'

let rig: Rig | null = null
afterEach(async () => {
  await stopRig(rig)
  rig = null
})

test('setup.copyCommand copies the check command, and setup.run has no action', async () => {
  const r = await startWorker({
    files: { ...realFiles, isExecutableFile: () => false }
  })
  rig = r
  const snapshot = await waitHealth(r, 'blocked')
  const sidecar = snapshot.health.checks.find((check) => check.id === 'sidecar')!
  assert.equal(sidecar.detail, MISSING_DETAIL)
  assert.deepEqual(sidecar.fix, { kind: 'command', command: MISSING_FIX })

  assert.deepEqual(await r.worker.request('setup.copyCommand', { check: 'sidecar' }), {
    ok: true,
    value: null
  })
  assert.deepEqual(r.clipboard.copied, [MISSING_FIX])

  const noCommand = await r.worker.request('setup.copyCommand', { check: 'path' })
  assert.deepEqual(noCommand, {
    ok: false,
    error: { code: 'invalid_input', message: errorText('invalid_input') }
  })
  const unknown = await r.worker.request('setup.copyCommand', {
    check: 'nope' as unknown as 'sidecar'
  })
  assert.equal(!unknown.ok && unknown.error.code, 'invalid_input')
  assert.equal(r.clipboard.copied.length, 1)

  r.clipboard.ok = false
  assert.deepEqual(await r.worker.request('setup.copyCommand', { check: 'sidecar' }), {
    ok: false,
    error: { code: 'backend_failed', message: errorText('backend_failed') }
  })

  assert.deepEqual(await r.worker.request('setup.run', { check: 'image' }), {
    ok: false,
    error: { code: 'invalid_input', message: errorText('invalid_input') }
  })
  assert.deepEqual(await r.worker.request('setup.run', {} as never), {
    ok: false,
    error: { code: 'invalid_input', message: errorText('invalid_input') }
  })
})

test('setup.recheck tries a missing sidecar at once and brings health back to ok', async () => {
  let installed = false
  const files = { ...realFiles, isExecutableFile: () => installed }
  const r = await startWorker({ files })
  rig = r
  await waitHealth(r, 'blocked')
  installed = true
  assert.deepEqual(await r.worker.request('setup.recheck'), { ok: true, value: null })
  await waitHealth(r, 'ok')
  assert.equal(r.spawner.children.length, 1)
  await until(
    () => r.requests().some((request) => request.path === '/v1/operator/workspaces/sync'),
    (sent) => sent
  )
})

test('a recheck after blocked is checking while its next snapshot is waited for, and a routine one keeps ok', async () => {
  const daemon: FakeDaemon = await createFakeDaemon({
    snapshot: daemonSnapshot({ backendError: 'Docker is not answering.' })
  })
  const r = await startWorker({ daemon })
  rig = r
  const blocked = await waitHealth(r, 'blocked')
  const shellsBefore = r.spawner.shells.length
  let release: () => void = () => {}
  const gate = new Promise<void>((resolve) => {
    release = resolve
  })
  daemon.override = (request) =>
    request.url === '/v1/operator/snapshot'
      ? gate.then(() => ({ json: { version: daemon.version(), snapshot: daemon.snapshot() } }))
      : undefined
  assert.deepEqual(await r.worker.request('setup.recheck'), { ok: true, value: null })
  const checking = await r.worker.request('state.get')
  assert.equal(checking.health.state, 'checking')
  assert.ok(r.spawner.shells.length > shellsBefore, 'the path check ran again')
  release()
  const again = await waitHealth(r, 'blocked')
  assert.equal(again.health.checks.find((check) => check.id === 'docker')!.detail, 'Docker is not answering.')
  assert.equal(blocked.health.state, 'blocked')

  daemon.override = null
  daemon.update({ backendError: null })
  await waitHealth(r, 'ok')

  const freshBefore = daemon.requests.filter((request) => request.url === '/v1/operator/snapshot').length
  const shellBefore = r.spawner.shells.length
  await r.worker.request('setup.recheck')
  const during = await r.worker.request('state.get')
  assert.equal(during.health.state, 'ok', 'a routine recheck never leaves ok')
  await until(
    () => daemon.requests.filter((request) => request.url === '/v1/operator/snapshot').length,
    (count) => count > freshBefore
  )
  await until(() => r.spawner.shells.length, (count) => count > shellBefore)
  assert.equal((await r.worker.request('state.get')).health.state, 'ok')
})
