import { afterEach, assert, test } from 'orca/testing'
import { errorText } from '../ui/core/result.ts'
import { realFiles, type Files } from './deps.ts'
import { UPDATE_CHECK_MS } from './sidecar/update.ts'
import { startWorker, stopRig, until, waitHealth, type Rig } from './testing/rig.ts'

const FIRST = '/first/bin/pasokon'
const SECOND = '/second/bin/pasokon'

function mutableFiles() {
  const executable = new Set([FIRST])
  const identities = new Map<string, string | null>([
    [FIRST, 'dev:1:100:1000'],
    [SECOND, 'dev:2:200:2000']
  ])
  const files: Files = {
    ...realFiles,
    isExecutableFile: (path) => executable.has(path),
    identity: (path) => identities.get(path) ?? null
  }
  return {
    files,
    setExecutable(path: string, present: boolean) {
      if (present) executable.add(path)
      else executable.delete(path)
    },
    setIdentity(path: string, identity: string | null) {
      identities.set(path, identity)
    }
  }
}

let rig: Rig | null = null
afterEach(async () => {
  await stopRig(rig)
  rig = null
})

test('an installed update shows the row, setup.run restarts once, and the row returns ok', async () => {
  const f = mutableFiles()
  const r = await startWorker({ files: f.files, env: { PATH: '/first/bin:/second/bin' } })
  rig = r
  const initial = await waitHealth(r)
  assert.equal(initial.health.state, 'ok')

  const refused = await r.worker.request('setup.run', { check: 'sidecar' })
  assert.deepEqual(refused, {
    ok: false,
    error: { code: 'invalid_input', message: errorText('invalid_input') }
  })
  assert.equal(r.spawner.children.length, 1)

  f.setIdentity(FIRST, 'dev:1:200:2000')
  await r.worker.request('setup.recheck')
  const row = await until(
    async () => (await r.worker.request('state.get')).health.checks.find((c) => c.id === 'sidecar'),
    (sidecar) => sidecar?.fix?.kind === 'action'
  )
  assert.equal(row!.status, 'failed')
  assert.equal(
    row!.detail,
    'A new pasokon program is installed. Restart the service to use it. Agents and people working now are interrupted for a moment.'
  )
  assert.deepEqual(row!.fix, { kind: 'action', label: 'Restart service' })
  assert.equal((await r.worker.request('state.get')).health.state, 'ok')

  assert.deepEqual(await r.worker.request('setup.run', { check: 'sidecar' }), {
    ok: true,
    value: null
  })
  await until(() => r.spawner.children.length, (count) => count === 2)
  assert.equal(r.spawner.children[0]!.child.stdinClosed, true)
  const cleared = await until(
    async () =>
      (await r.worker.request('state.get')).health.checks.find((c) => c.id === 'sidecar'),
    (sidecar) => sidecar?.status === 'ok' && sidecar.fix === null
  )
  assert.equal(cleared!.detail, '')
  const final = await waitHealth(r, 'ok')
  assert.equal(final.health.state, 'ok')
})

test('a program that changes again between spawn and ready still shows the row', async () => {
  const f = mutableFiles()
  const r = await startWorker({ files: f.files, env: { PATH: '/first/bin:/second/bin' } })
  rig = r
  await waitHealth(r)
  const row = async () =>
    (await r.worker.request('state.get')).health.checks.find((c) => c.id === 'sidecar')
  f.setIdentity(FIRST, 'dev:1:200:2000')
  await r.worker.request('setup.recheck')
  await until(row, (sidecar) => sidecar?.fix?.kind === 'action')

  const readyFor = r.spawner.readyFor
  r.spawner.readyFor = () => {
    f.setIdentity(FIRST, 'dev:1:300:3000')
    return readyFor()
  }
  await r.worker.request('setup.run', { check: 'sidecar' })
  await until(() => r.spawner.children.length, (count) => count === 2)
  await waitHealth(r, 'ok')
  assert.equal((await row())!.fix?.kind, 'action')
})

test('the 30 s check finds a program installed at another path, and a missing file is not an update', async () => {
  const f = mutableFiles()
  const r = await startWorker({ files: f.files, env: { PATH: '/first/bin:/second/bin' } })
  rig = r
  await waitHealth(r)

  f.setExecutable(FIRST, false)
  await r.clock.advance(UPDATE_CHECK_MS)
  const stillOk = await r.worker.request('state.get')
  assert.equal(
    stillOk.health.checks.find((c) => c.id === 'sidecar')!.status,
    'ok',
    'nothing found is not an update'
  )

  f.setExecutable(SECOND, true)
  await r.clock.advance(UPDATE_CHECK_MS)
  const row = await until(
    async () => (await r.worker.request('state.get')).health.checks.find((c) => c.id === 'sidecar'),
    (sidecar) => sidecar?.fix?.kind === 'action'
  )
  assert.equal(row!.status, 'failed')
  assert.equal((await r.worker.request('state.get')).health.state, 'ok')
})
