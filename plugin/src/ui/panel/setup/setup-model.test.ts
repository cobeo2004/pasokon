import { assert, test } from 'orca/testing'
import type { HealthCheck, Snapshot } from '../../../protocol.ts'
import { snapshot } from '../../testing/snapshots.ts'
import { setupModel } from './setup-model.ts'

const check = (id: HealthCheck['id'], over: Partial<HealthCheck> = {}): HealthCheck => ({
  id,
  title: `The ${id}`,
  status: 'failed',
  detail: `${id} is wrong.`,
  fix: null,
  progress: null,
  ...over
})
const command = { kind: 'command', command: 'open -a Docker' } as const
const action = { kind: 'action', label: 'Download' } as const
const health = (checks: HealthCheck[], state: Snapshot['health']['state'] = 'blocked') =>
  snapshot(1, { health: { state, checks } })

type Input = Parameters<typeof setupModel>[0]
const model = (checks: HealthCheck[], over: Partial<Input> = {}) =>
  setupModel({
    snapshot: health(checks),
    lost: false,
    running: new Set(),
    copied: new Set(),
    refused: new Map(),
    rechecking: false,
    recheckRefused: null,
    ...over
  })!
const row = (over: Partial<HealthCheck>, input: Partial<Input> = {}) => model([check('docker', over)], input).rows[0]!

test('there is no list without a Snapshot, or while health is ok', () => {
  const nothing = { lost: false, running: new Set<never>(), copied: new Set<never>(), refused: new Map<never, never>() }
  const of = (next: Snapshot | null) => setupModel({ ...nothing, snapshot: next, rechecking: false, recheckRefused: null })
  assert.equal(of(null), null)
  assert.equal(of(health([check('docker')], 'ok')), null)
})

test('the heading says whether it is blocked or checking, and lost contact replaces both', () => {
  assert.equal(model([]).heading, "pasokon isn't ready yet")
  assert.equal(model([], { snapshot: health([], 'checking') }).heading, 'Checking…')
  const lost = 'Lost contact with pasokon. Trying again…'
  assert.equal(model([], { lost: true }).heading, lost)
  assert.equal(model([], { lost: true, snapshot: health([], 'checking') }).heading, lost)
})

test('one row for each check in the order given, each with its status in words', () => {
  const rows = model([
    check('memory', { status: 'ok', detail: '' }),
    check('docker', { status: 'checking' }),
    check('image'),
    check('lume', { status: 'optional_missing' })
  ]).rows
  assert.deepEqual(
    rows.map((found) => [found.id, found.word, found.title, found.detail, found.muted]),
    [
      ['memory', 'Ready', 'The memory', null, false],
      ['docker', 'Checking…', 'The docker', 'docker is wrong.', false],
      ['image', 'Needs fixing', 'The image', 'image is wrong.', false],
      ['lume', 'Optional', 'The lume', 'lume is wrong.', true]
    ]
  )
})

test('a command shows only for a check that failed or is an optional one missing', () => {
  const shown = { kind: 'command', command: 'open -a Docker', label: 'Copy', disabled: false }
  assert.deepEqual(row({ fix: command }).fix, shown)
  assert.deepEqual(row({ fix: command, status: 'optional_missing' }).fix, shown)
  assert.equal(row({ fix: command, status: 'ok' }).fix, null)
  assert.equal(row({ fix: command, status: 'checking' }).fix, null)
  assert.equal(row({}).fix, null)
})

test('Copy reads Copied for the check just copied, and is off without contact', () => {
  assert.deepEqual(row({ fix: command }, { copied: new Set(['docker']) }).fix, {
    kind: 'command',
    command: 'open -a Docker',
    label: 'Copied',
    disabled: false
  })
  assert.equal(row({ fix: command }, { lost: true }).fix?.disabled, true)
})

test('an action is off while unanswered, in progress, checking or without contact', () => {
  const of = (over: Partial<HealthCheck> = {}, input: Partial<Input> = {}) => row({ fix: action, ...over }, input).fix
  assert.deepEqual(of(), { kind: 'action', label: 'Download', disabled: false })
  assert.deepEqual(of({ status: 'optional_missing' }), { kind: 'action', label: 'Download', disabled: false })
  assert.equal(of({}, { running: new Set(['docker']) })!.disabled, true)
  assert.equal(of({ progress: 0 })!.disabled, true)
  assert.equal(of({ status: 'checking' })!.disabled, true)
  assert.equal(of({}, { lost: true })!.disabled, true)
  assert.equal(of({ status: 'ok' }), null)
})

test('the bar follows the check: a whole percent, or no value while it checks an action', () => {
  const of = (over: Partial<HealthCheck>) => row({ fix: action, ...over }).progress
  assert.deepEqual(of({ status: 'checking', progress: 0.425 }), { percent: 42 })
  assert.deepEqual(of({ progress: 0 }), { percent: 0 })
  assert.deepEqual(of({ status: 'checking', progress: 0.29 }), { percent: 29 })
  assert.deepEqual(of({ status: 'checking', progress: 1 }), { percent: 100 })
  assert.deepEqual(of({ status: 'checking' }), { percent: null })
  assert.equal(of({}), null)
  assert.equal(row({ status: 'checking' }).progress, null)
})

test('a refusal stays with its own row, and goes when there is no longer a button to press', () => {
  const refused = new Map([['docker' as const, 'Docker did not start.']])
  const rows = model([check('docker', { fix: action }), check('image', { fix: action })], { refused }).rows
  assert.deepEqual(rows.map((found) => found.refused), ['Docker did not start.', null])
  assert.equal(row({ fix: action, status: 'ok' }, { refused }).refused, null)
})

test('Check again is off while unanswered, while checking or without contact', () => {
  assert.deepEqual(model([]).recheck, { disabled: false, refused: null })
  assert.equal(model([], { rechecking: true }).recheck.disabled, true)
  assert.equal(model([], { snapshot: health([], 'checking') }).recheck.disabled, true)
  assert.equal(model([], { lost: true }).recheck.disabled, true)
  assert.equal(model([], { recheckRefused: 'No answer.' }).recheck.refused, 'No answer.')
})
