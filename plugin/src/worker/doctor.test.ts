import { afterEach, assert, test } from 'orca/testing'
import { realFiles, type Files } from './deps.ts'
import { DOCTOR_TIMEOUT_MS } from './sidecar/doctor.ts'
import type { FakeDoctorBehavior } from './testing/fake-spawn.ts'
import { startWorker, stopRig, until, waitHealth, type Rig } from './testing/rig.ts'

const IMAGE = 'ghcr.io/trycua/linux:24.04@sha256:abc123'

type Row = { status: string; detail: string; command: string | null }

function doctorLine(memory: Row, image: Row): string {
  return JSON.stringify({
    ok: true,
    checks: [
      { id: 'memory', title: 'Docker memory', ...memory },
      { id: 'image', title: 'Desktop image', ...image }
    ]
  })
}

let rig: Rig | null = null
afterEach(async () => {
  await stopRig(rig)
  rig = null
})

test('doctor rows show after docker with the image fix and never block health', async () => {
  const r = await startWorker({
    doctorBehavior: {
      stdout: doctorLine(
        { status: 'ok', detail: '', command: null },
        {
          status: 'optional_missing',
          detail: 'Not downloaded yet. The first computer downloads it, about 5 GB.',
          command: `docker pull ${IMAGE}`
        }
      ),
      code: 0
    }
  })
  rig = r
  await waitHealth(r)
  const checks = await until(
    async () => (await r.worker.request('state.get')).health.checks,
    (list) => list.some((check) => check.id === 'image')
  )
  assert.deepEqual(
    checks.map((check) => check.id),
    ['orca', 'sidecar', 'docker', 'memory', 'image', 'path']
  )
  const memory = checks.find((check) => check.id === 'memory')!
  assert.equal(memory.title, 'Docker memory')
  assert.equal(memory.status, 'ok')
  assert.equal(memory.detail, '')
  assert.equal(memory.fix, null)
  const image = checks.find((check) => check.id === 'image')!
  assert.equal(image.title, 'Desktop image')
  assert.equal(image.status, 'optional_missing')
  assert.equal(
    image.detail,
    'Not downloaded yet. The first computer downloads it, about 5 GB.'
  )
  assert.deepEqual(image.fix, { kind: 'command', command: `docker pull ${IMAGE}` })
  assert.equal((await r.worker.request('state.get')).health.state, 'ok')
})

test('skipped doctor rows are hidden', async () => {
  const r = await startWorker()
  rig = r
  await waitHealth(r)
  await until(() => r.spawner.doctors.length, (count) => count > 0)
  await r.clock.advance(0)
  const checks = (await r.worker.request('state.get')).health.checks
  assert.equal(checks.some((check) => check.id === 'memory'), false)
  assert.equal(checks.some((check) => check.id === 'image'), false)
})

test('wrong JSON, too long detail, bad command text and an old program give no rows', async () => {
  const cases: { name: string; behavior: FakeDoctorBehavior }[] = [
    { name: 'wrong JSON', behavior: { stdout: 'not json', code: 0 } },
    {
      name: 'too long',
      behavior: {
        stdout: doctorLine(
          { status: 'ok', detail: 'x'.repeat(301), command: null },
          { status: 'ok', detail: '', command: null }
        ),
        code: 0
      }
    },
    {
      name: 'bad command',
      behavior: {
        stdout: doctorLine(
          { status: 'ok', detail: '', command: null },
          { status: 'optional_missing', detail: 'Missing.', command: 'rm -rf /' }
        ),
        code: 0
      }
    },
    { name: 'old program', behavior: { stdout: '', stderr: 'usage: pasokon\n', code: 2 } }
  ]
  for (const item of cases) {
    const r = await startWorker({ doctorBehavior: item.behavior })
    rig = r
    await waitHealth(r)
    const child = await until(
      () => r.spawner.doctors[0]?.child,
      (value) => value?.closed === true
    )
    assert.equal(child.stdinClosed, true, item.name)
    await r.clock.advance(0)
    const checks = (await r.worker.request('state.get')).health.checks
    assert.equal(checks.some((check) => check.id === 'memory'), false, item.name)
    assert.equal(checks.some((check) => check.id === 'image'), false, item.name)
    await stopRig(r)
    rig = null
  }
})

test('invalid later output removes rows, a Docker error removes them, and recovery runs doctor again', async () => {
  const good = doctorLine(
    { status: 'ok', detail: '', command: null },
    { status: 'ok', detail: '', command: null }
  )
  const r = await startWorker({ doctorBehavior: { stdout: good, code: 0 } })
  rig = r
  await r.daemon.update({ backendError: null })
  await waitHealth(r)
  await until(
    async () => (await r.worker.request('state.get')).health.checks,
    (checks) => checks.some((check) => check.id === 'memory')
  )

  r.spawner.doctorBehavior = { stdout: 'not json', code: 0 }
  await r.worker.request('setup.recheck')
  await until(() => r.spawner.doctors.length, (count) => count >= 2)
  await r.clock.advance(0)
  await until(
    async () => (await r.worker.request('state.get')).health.checks,
    (checks) => !checks.some((check) => check.id === 'memory')
  )

  r.spawner.doctorBehavior = { stdout: good, code: 0 }
  await r.worker.request('setup.recheck')
  await until(
    async () => (await r.worker.request('state.get')).health.checks,
    (checks) => checks.some((check) => check.id === 'memory')
  )
  r.daemon.update({ backendError: 'Docker is not answering.' })
  await until(
    async () => (await r.worker.request('state.get')).health.checks,
    (checks) => !checks.some((check) => check.id === 'memory')
  )
  const before = r.spawner.doctors.length
  r.daemon.update({ backendError: null })
  await until(
    async () => (await r.worker.request('state.get')).health.checks,
    (checks) => checks.some((check) => check.id === 'memory')
  )
  assert.ok(r.spawner.doctors.length > before)
})

test('doctor times out after 25 s with SIGTERM and gives no rows', async () => {
  const r = await startWorker({ doctorBehavior: { hang: true } })
  rig = r
  await waitHealth(r)
  const child = await until(() => r.spawner.doctors[0]?.child, (value) => value !== undefined)
  assert.equal(child.stdinClosed, true)
  assert.deepEqual(child.signals, [])
  await r.clock.advance(DOCTOR_TIMEOUT_MS)
  assert.deepEqual(child.signals, ['SIGTERM'])
  await r.clock.advance(0)
  const checks = (await r.worker.request('state.get')).health.checks
  assert.equal(checks.some((check) => check.id === 'memory'), false)
  assert.equal(checks.some((check) => check.id === 'image'), false)
})

test('deactivate stops the update timer and kills a running doctor', async () => {
  const r = await startWorker({ doctorBehavior: { hang: true } })
  rig = r
  await waitHealth(r)
  const child = await until(() => r.spawner.doctors[0]?.child, (value) => value !== undefined)
  await r.stop()
  rig = null
  assert.deepEqual(child.signals, ['SIGTERM'])
  await r.clock.advance(60_000)
  assert.equal(r.spawner.doctors.length, 1)
})

test('doctor path, stderr and output markers reach no log', async () => {
  const MARKER = 'DOCTOR-MARKER-5a6b7c'
  const path = `/tmp/${MARKER}/bin`
  const executable = `${path}/pasokon`
  const files: Files = {
    ...realFiles,
    isExecutableFile: (candidate) => candidate === executable,
    identity: (candidate) => (candidate === executable ? 'dev:1:100:1000' : null)
  }
  const r = await startWorker({
    files,
    env: { PATH: path },
    doctorBehavior: {
      stdout: `{"broken":"${MARKER}"}`,
      stderr: `stderr ${MARKER}\n`,
      code: 1
    }
  })
  rig = r
  await waitHealth(r)
  await until(() => r.spawner.doctors[0]?.child.closed, (closed) => closed === true)
  await r.clock.advance(0)
  assert.ok(r.spawner.doctors[0]!.path.includes(MARKER))
  assert.equal(r.worker.logs.join('\n').includes(MARKER), false)
})
