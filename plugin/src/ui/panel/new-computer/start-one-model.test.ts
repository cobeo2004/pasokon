import { assert, test } from 'orca/testing'
import type { Snapshot, Space } from '../../../protocol.ts'
import { snapshot, space } from '../../testing/snapshots.ts'
import { startOneModel } from './start-one-model.ts'

const app = { id: 'ws-app', name: 'app', local: true }
const nothing = { pending: new Set<string>(), refused: new Map<string, string>() }

const model = (over: Partial<Snapshot> = {}, { lost = false, shown = null as Space | null } = {}) =>
  startOneModel({ snapshot: snapshot(1, { focused: app, ...over }), lost, space: shown, ...nothing })

test('it is offered to a local workspace that has no computer, when none is shown', () => {
  assert.deepEqual(model(), { workspace: { id: 'ws-app', name: 'app' }, label: 'Start one', disabled: false, refused: null })
})

test('it is not offered otherwise', () => {
  const bound = space('x', { workspace: { id: 'ws-app', name: 'app' } })
  assert.equal(model({ spaces: [bound] }), null)
  assert.equal(model({ focused: { ...app, local: false } }), null)
  assert.equal(model({ focused: null }), null)
  assert.equal(model({ health: { state: 'blocked', checks: [] } }), null)
  assert.equal(model({ health: { state: 'checking', checks: [] } }), null)
  assert.equal(model({}, { shown: space('other') }), null)
  assert.equal(startOneModel({ snapshot: null, lost: false, space: null, ...nothing }), null)
})

test('a computer of another workspace does not stand in the way', () => {
  const other = space('x', { workspace: { id: 'ws-docs', name: 'docs' } })
  assert.equal(model({ spaces: [other] })?.label, 'Start one')
})

test('it is off without contact, and while it is being made', () => {
  assert.equal(model({}, { lost: true })?.disabled, true)
  const busy = startOneModel({ snapshot: snapshot(1, { focused: app }), lost: false, space: null, ...nothing, pending: new Set(['ws-app']) })
  assert.deepEqual([busy?.label, busy?.disabled], ['Creating…', true])
})

test('a refusal belongs to its workspace', () => {
  const refused = new Map([['ws-app', 'No.']])
  const at = (focused: Snapshot['focused']) =>
    startOneModel({ snapshot: snapshot(1, { focused }), lost: false, space: null, pending: new Set(), refused })?.refused
  assert.equal(at(app), 'No.')
  assert.equal(at({ id: 'ws-docs', name: 'docs', local: true }), null)
})
