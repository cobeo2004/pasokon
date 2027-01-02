import { assert, test } from 'orca/testing'
import {
  applyHealth,
  DOCKER_BLOCK_MS,
  healthDeadline,
  healthOf,
  initialHealth,
  MISSING_DETAIL,
  MISSING_FIX,
  PATH_FAILED_DETAIL,
  SIDECAR_STOPPED_DETAIL,
  type HealthEvent,
  type HealthRecord
} from './health.ts'

const run = (start: HealthRecord, events: [HealthEvent, number][]): HealthRecord =>
  events.reduce((record, [event, now]) => applyHealth(record, event, now), start)

test('checks start in order, with checking before the first result', () => {
  const record = initialHealth(0)
  assert.equal(record.state, 'checking')
  const health = healthOf(record)
  assert.deepEqual(
    health.checks.map((check) => [check.id, check.title, check.status]),
    [
      ['orca', 'Orca', 'ok'],
      ['sidecar', 'pasokon sidecar', 'checking'],
      ['docker', 'Docker', 'checking'],
      ['path', 'pasokon on PATH', 'checking']
    ]
  )
  assert.ok(health.checks.every((check) => check.progress === null))
  assert.ok(health.checks.every((check) => check.detail === ''))
})

test('a missing or wrong sidecar is blocked with its message and fix', () => {
  const missing = applyHealth(initialHealth(0), { type: 'sidecar', sidecar: { kind: 'missing' } }, 0)
  assert.equal(missing.state, 'blocked')
  const sidecar = missing.checks.find((check) => check.id === 'sidecar')!
  assert.equal(sidecar.status, 'failed')
  assert.equal(sidecar.detail, MISSING_DETAIL)
  assert.deepEqual(sidecar.fix, { kind: 'command', command: MISSING_FIX })

  const wrong = applyHealth(
    initialHealth(0),
    { type: 'sidecar', sidecar: { kind: 'wrong', detail: 'The wrong version.' } },
    0
  )
  assert.equal(wrong.state, 'blocked')
  assert.equal(
    wrong.checks.find((check) => check.id === 'sidecar')!.detail,
    'The pasokon service is the wrong version. This plugin needs version 0.1.0. In the pasokon repository, run this command.'
  )
  assert.deepEqual(wrong.checks.find((check) => check.id === 'sidecar')!.fix, {
    kind: 'command',
    command: MISSING_FIX
  })

  const failed = applyHealth(
    initialHealth(0),
    { type: 'sidecar', sidecar: { kind: 'failed', detail: 'Another pasokon service is already running.' } },
    0
  )
  assert.equal(failed.state, 'blocked')
  assert.equal(
    failed.checks.find((check) => check.id === 'sidecar')!.detail,
    'Another pasokon service is already running.'
  )
})

test('the first good snapshot makes health ok, and a failed path never blocks', () => {
  let record = initialHealth(0)
  record = applyHealth(record, { type: 'path', path: 'failed' }, 0)
  assert.equal(record.state, 'checking')
  record = applyHealth(record, { type: 'daemonReady', run: 1 }, 0)
  assert.equal(record.state, 'checking')
  record = applyHealth(record, { type: 'snapshot', backendError: null }, 1)
  assert.equal(record.state, 'ok')
  const path = record.checks.find((check) => check.id === 'path')!
  assert.equal(path.status, 'failed')
  assert.equal(path.detail, PATH_FAILED_DETAIL)
  assert.equal(path.fix, null)
  assert.equal(record.checks.find((check) => check.id === 'docker')!.status, 'ok')
})

test('Docker failing on the first snapshot blocks at once', () => {
  let record = initialHealth(0)
  record = applyHealth(record, { type: 'daemonReady', run: 1 }, 0)
  record = applyHealth(record, { type: 'snapshot', backendError: 'Docker is not answering.' }, 10)
  assert.equal(record.state, 'blocked')
  assert.equal(record.checks.find((check) => check.id === 'docker')!.detail, 'Docker is not answering.')
  assert.equal(healthDeadline(record), null)
})

test('once ok, a Docker failure blocks only after 12 s and a recovery clears it', () => {
  let record = initialHealth(0)
  record = applyHealth(record, { type: 'daemonReady', run: 1 }, 0)
  record = applyHealth(record, { type: 'snapshot', backendError: null }, 0)
  assert.equal(record.state, 'ok')

  record = applyHealth(record, { type: 'snapshot', backendError: 'Docker is not answering.' }, 100)
  assert.equal(record.state, 'ok')
  assert.equal(healthDeadline(record), 100 + DOCKER_BLOCK_MS)
  record = applyHealth(record, { type: 'tick' }, 100 + 11_000)
  assert.equal(record.state, 'ok', 'at 11 s')
  record = applyHealth(record, { type: 'tick' }, 100 + 12_000)
  assert.equal(record.state, 'blocked', 'at 12 s')
  assert.equal(healthDeadline(record), null)

  let recovered = initialHealth(0)
  recovered = applyHealth(recovered, { type: 'daemonReady', run: 1 }, 0)
  recovered = applyHealth(recovered, { type: 'snapshot', backendError: null }, 0)
  recovered = applyHealth(recovered, { type: 'snapshot', backendError: 'Docker went away.' }, 100)
  recovered = applyHealth(recovered, { type: 'tick' }, 100 + 11_000)
  recovered = applyHealth(recovered, { type: 'snapshot', backendError: null }, 100 + 11_500)
  assert.equal(recovered.state, 'ok')
  recovered = applyHealth(recovered, { type: 'snapshot', backendError: 'Docker went away.' }, 200_000)
  recovered = applyHealth(recovered, { type: 'tick' }, 200_000 + 11_000)
  assert.equal(recovered.state, 'ok', 'a new failure starts a new 12 s window')
})

test('a routine recheck never leaves ok; a recheck after blocked is checking until it ends', () => {
  let ok = initialHealth(0)
  ok = applyHealth(ok, { type: 'daemonReady', run: 1 }, 0)
  ok = applyHealth(ok, { type: 'snapshot', backendError: null }, 0)
  ok = applyHealth(ok, { type: 'recheckStart' }, 10)
  assert.equal(ok.state, 'ok')
  ok = applyHealth(ok, { type: 'recheckEnd' }, 20)
  assert.equal(ok.state, 'ok')

  let blocked = applyHealth(initialHealth(0), { type: 'sidecar', sidecar: { kind: 'missing' } }, 0)
  assert.equal(blocked.state, 'blocked')
  blocked = applyHealth(blocked, { type: 'recheckStart' }, 10)
  assert.equal(blocked.state, 'checking')
  blocked = applyHealth(blocked, { type: 'recheckEnd' }, 20)
  assert.equal(blocked.state, 'blocked')
})

test('a lost daemon blocks and keeps the sidecar message', () => {
  let record = initialHealth(0)
  record = applyHealth(record, { type: 'daemonReady', run: 1 }, 0)
  record = applyHealth(record, { type: 'snapshot', backendError: null }, 0)
  record = applyHealth(record, { type: 'daemonLost' }, 100)
  assert.equal(record.state, 'blocked')
  assert.equal(record.checks.find((check) => check.id === 'sidecar')!.detail, SIDECAR_STOPPED_DETAIL)
  assert.equal(record.checks.find((check) => check.id === 'docker')!.status, 'ok')
})

test('a fresh daemon run waits for its first snapshot again', () => {
  const events: [HealthEvent, number][] = [
    [{ type: 'daemonReady', run: 1 }, 0],
    [{ type: 'snapshot', backendError: null }, 0],
    [{ type: 'daemonLost' }, 10],
    [{ type: 'daemonReady', run: 2 }, 20]
  ]
  const record = run(initialHealth(0), events)
  assert.equal(record.state, 'checking')
  const after = applyHealth(record, { type: 'snapshot', backendError: 'Docker is not answering.' }, 30)
  assert.equal(after.state, 'blocked', 'a failure on the first snapshot of a run blocks at once')
})
