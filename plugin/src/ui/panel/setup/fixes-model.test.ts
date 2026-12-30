import { assert, test } from 'orca/testing'
import type { CheckId, HealthCheck, Snapshot } from '../../../protocol.ts'
import { snapshot } from '../../testing/snapshots.ts'
import { fixesModel, fixesText, toFix } from './fixes-model.ts'

const check = (id: CheckId, over: Partial<HealthCheck> = {}): HealthCheck => ({
  id,
  title: `The ${id}`,
  status: 'failed',
  detail: `${id} is wrong.`,
  fix: { kind: 'action', label: 'Download' },
  progress: null,
  ...over
})
const health = (checks: HealthCheck[], state: Snapshot['health']['state'] = 'ok') =>
  snapshot(1, { health: { state, checks } })
const none = new Set<CheckId>()
const nothing = { lost: false, running: new Set<CheckId>(), copied: new Set<CheckId>(), refused: new Map<CheckId, string>(), rechecking: false, recheckRefused: null }

test('the text counts the things', () => {
  assert.deepEqual([fixesText(1), fixesText(3)], ['1 thing needs fixing', '3 things need fixing'])
})

test('only failed checks count, and only while health is ok', () => {
  const checks = [
    check('orca', { status: 'ok' }),
    check('path'),
    check('lume', { status: 'optional_missing' }),
    check('memory', { status: 'checking', progress: 0.5 }),
    check('image')
  ]
  assert.deepEqual(toFix(health(checks), none), ['path', 'image'])
  assert.deepEqual(toFix(health(checks, 'blocked'), none), [])
  assert.deepEqual(toFix(health(checks, 'checking'), none), [])
  assert.deepEqual(toFix(null, none), [])
})

test('one that was listed stays while it is being fixed, until it is ok', () => {
  const listed = new Set<CheckId>(['image'])
  const after = (over: Partial<HealthCheck>) => toFix(health([check('image', over)]), listed)
  assert.deepEqual(after({ status: 'checking' }), ['image'])
  assert.deepEqual(after({ status: 'optional_missing', progress: 0.2 }), ['image'])
  assert.deepEqual(after({ status: 'ok', progress: 1 }), [])
  assert.deepEqual(after({ status: 'optional_missing' }), [])
})

test('the list is Setup’s, of those checks alone, with no heading of its own', () => {
  const next = health([check('orca', { status: 'ok' }), check('path'), check('image', { status: 'checking', progress: 0.42 })])
  const model = fixesModel({ ...nothing, snapshot: next }, new Set(['image']))!
  assert.equal(model.heading, '')
  assert.deepEqual(model.rows.map((row) => [row.id, row.word, row.fix?.disabled, row.progress?.percent]), [
    ['path', 'Needs fixing', false, undefined],
    ['image', 'Checking…', true, 42]
  ])
  assert.equal(model.recheck.disabled, false)
  const lost = fixesModel({ ...nothing, snapshot: next, lost: true }, none)!
  assert.deepEqual([lost.rows[0]!.fix!.disabled, lost.recheck.disabled], [true, true])
})

test('there is no list with nothing to fix, or while health is not ok', () => {
  assert.equal(fixesModel({ ...nothing, snapshot: health([check('path', { status: 'ok' })]) }, none), null)
  assert.equal(fixesModel({ ...nothing, snapshot: health([check('path')], 'blocked') }, none), null)
})
