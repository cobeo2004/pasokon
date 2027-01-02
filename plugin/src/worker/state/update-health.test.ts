import { assert, test } from 'orca/testing'
import {
  applyHealth,
  initialHealth,
  MISSING_FIX,
  type HealthRecord
} from './health.ts'

const okThroughSnapshot = (): HealthRecord => {
  let record = initialHealth(0)
  record = applyHealth(record, { type: 'daemonReady', run: 1 }, 0)
  return applyHealth(record, { type: 'snapshot', backendError: null }, 0)
}

test('an installed update makes the sidecar row failed with an action but keeps health ok', () => {
  let record = okThroughSnapshot()
  assert.equal(record.state, 'ok')
  record = applyHealth(record, { type: 'update', ready: true }, 10)
  assert.equal(record.state, 'ok')
  const sidecar = record.checks.find((check) => check.id === 'sidecar')!
  assert.equal(sidecar.status, 'failed')
  assert.equal(
    sidecar.detail,
    'A new pasokon program is installed. Restart the service to use it. Agents and people working now are interrupted for a moment.'
  )
  assert.deepEqual(sidecar.fix, { kind: 'action', label: 'Restart service' })

  record = applyHealth(record, { type: 'daemonReady', run: 2 }, 20)
  assert.equal(record.updateReady, false)
  assert.equal(record.checks.find((check) => check.id === 'sidecar')!.status, 'ok')
})

test('wrong version detail and install command are the fixed ones', () => {
  const record = applyHealth(
    initialHealth(0),
    { type: 'sidecar', sidecar: { kind: 'wrong', detail: 'ignored' } },
    0
  )
  const sidecar = record.checks.find((check) => check.id === 'sidecar')!
  assert.equal(
    sidecar.detail,
    'The pasokon service is the wrong version. This plugin needs version 0.1.0. In the pasokon repository, run this command.'
  )
  assert.deepEqual(sidecar.fix, { kind: 'command', command: MISSING_FIX })
  assert.equal(record.state, 'blocked')
})

test('memory and image rows follow docker, keep their fixes, and never change health.state', () => {
  let record = okThroughSnapshot()
  record = applyHealth(
    record,
    {
      type: 'doctor',
      doctor: {
        memory: { status: 'failed', detail: 'Docker has 1024 MB of memory.', command: null },
        image: {
          status: 'optional_missing',
          detail: 'Not downloaded yet.',
          command: 'docker pull ghcr.io/trycua/linux:24.04'
        }
      }
    },
    10
  )
  assert.equal(record.state, 'ok')
  assert.deepEqual(
    record.checks.map((check) => check.id),
    ['orca', 'sidecar', 'docker', 'memory', 'image', 'path']
  )
  const memory = record.checks.find((check) => check.id === 'memory')!
  assert.equal(memory.title, 'Docker memory')
  assert.equal(memory.status, 'failed')
  assert.equal(memory.detail, 'Docker has 1024 MB of memory.')
  assert.equal(memory.fix, null)
  const image = record.checks.find((check) => check.id === 'image')!
  assert.equal(image.title, 'Desktop image')
  assert.equal(image.status, 'optional_missing')
  assert.deepEqual(image.fix, {
    kind: 'command',
    command: 'docker pull ghcr.io/trycua/linux:24.04'
  })
})

test('skipped rows, null doctor results and Docker errors remove memory and image', () => {
  let record = okThroughSnapshot()
  record = applyHealth(
    record,
    {
      type: 'doctor',
      doctor: {
        memory: { status: 'skipped', detail: 'Docker has to run first.', command: null },
        image: { status: 'ok', detail: '', command: null }
      }
    },
    10
  )
  assert.equal(record.checks.some((check) => check.id === 'memory'), false)
  assert.equal(record.checks.some((check) => check.id === 'image'), true)
  record = applyHealth(record, { type: 'doctor', doctor: null }, 20)
  assert.equal(record.checks.some((check) => check.id === 'memory'), false)
  assert.equal(record.checks.some((check) => check.id === 'image'), false)

  record = applyHealth(
    record,
    {
      type: 'doctor',
      doctor: {
        memory: { status: 'ok', detail: '', command: null },
        image: { status: 'ok', detail: '', command: null }
      }
    },
    30
  )
  assert.equal(record.checks.some((check) => check.id === 'memory'), true)
  record = applyHealth(record, { type: 'snapshot', backendError: 'Docker went away.' }, 40)
  assert.equal(record.checks.some((check) => check.id === 'memory'), false)
  assert.equal(record.checks.some((check) => check.id === 'image'), false)
})
