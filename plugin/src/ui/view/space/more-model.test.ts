import { assert, test } from 'orca/testing'
import type { Space, SpaceStatus } from '../../../protocol.ts'
import { remoteSpace, space } from '../../testing/snapshots.ts'
import { moreItems, type External } from './more-model.ts'

const ready: External = { kind: 'ready' }
const can = { teleport: false, clipboard: true, externalViewer: true, reset: true, suspend: true }
const DETAIL = 'Closes when you hand back. Open it again to watch.'
const OFF = 'It is not running'

const items = (over: Partial<Space> = {}, external: External = ready) => moreItems(space('app', over), external)
/** Each item as `label`, or `label: why it cannot run`. */
const read = (status: SpaceStatus, over: Partial<Space> = {}) =>
  items({ status, ...over }).map((item) => (item.disabled ? `${item.label}: ${item.disabled}` : item.label))

test('running: everything, in order', () => {
  assert.deepEqual(read({ kind: 'running' }), [
    'Open External Viewer',
    'Restart',
    'Suspend',
    'Stop…',
    'Reset…',
    'Delete…'
  ])
})

test('paused: Resume in the place of Suspend, and Stop still works', () => {
  assert.deepEqual(read({ kind: 'suspended', why: 'idle' }), [
    `Open External Viewer: ${OFF}`,
    `Restart: ${OFF}`,
    'Resume',
    'Stop…',
    'Reset…',
    'Delete…'
  ])
})

test('off: only what does not need it running', () => {
  assert.deepEqual(read({ kind: 'stopped' }), [
    `Open External Viewer: ${OFF}`,
    `Restart: ${OFF}`,
    `Suspend: ${OFF}`,
    `Stop…: ${OFF}`,
    'Reset…',
    'Delete…'
  ])
})

test('failed: it can be restarted', () => {
  assert.deepEqual(read({ kind: 'failed', message: 'It broke.' }), [
    `Open External Viewer: ${OFF}`,
    'Restart',
    `Suspend: ${OFF}`,
    `Stop…: ${OFF}`,
    'Reset…',
    'Delete…'
  ])
})

test('busy: nothing runs, and each says what is happening', () => {
  assert.deepEqual(read({ kind: 'busy', op: 'resetting' }), [
    'Open External Viewer: Resetting…',
    'Restart: Resetting…',
    'Suspend: Resetting…',
    'Stop…: Resetting…',
    'Reset…: Resetting…',
    'Delete…: Resetting…'
  ])
})

test('what the computer cannot do is left out', () => {
  const ids = (over: Partial<typeof can>, status: SpaceStatus = { kind: 'running' }) =>
    items({ can: { ...can, ...over }, status }).map((item) => item.id)
  assert.deepEqual(ids({ suspend: false }), ['external', 'restart', 'stop', 'reset', 'delete'])
  assert.deepEqual(ids({ reset: false }), ['external', 'restart', 'suspend', 'stop', 'delete'])
  assert.deepEqual(ids({ externalViewer: false }), ['restart', 'suspend', 'stop', 'reset', 'delete'])
  // One that is paused can still be resumed, or it would have no way back from this menu.
  assert.deepEqual(ids({ suspend: false }, { kind: 'suspended', why: 'person' }), [
    'external',
    'restart',
    'resume',
    'stop',
    'reset',
    'delete'
  ])
})

test('a remote Space is removed, not deleted', () => {
  assert.equal(items({ backend: 'remote' }).at(-1)!.label, 'Remove…')
})

test('the external viewer waits for its address, and says what closes it', () => {
  const external = (state: External) => items({}, state)[0]!
  assert.deepEqual(external(ready), { id: 'external', label: 'Open External Viewer', detail: DETAIL, disabled: null })
  assert.equal(external({ kind: 'preparing' }).disabled, 'Preparing…')
  assert.equal(external({ kind: 'failed', message: 'No viewer.' }).disabled, 'No viewer.')
})

test('a surface can leave Delete out', () => {
  assert.equal(moreItems(space('app'), ready, { remove: false }).at(-1)!.id, 'reset')
  assert.equal(moreItems(space('app'), ready).at(-1)!.id, 'delete')
})

test('while contact is lost every item says so, whatever else would stop it', () => {
  const lost = moreItems(space('app', { status: { kind: 'stopped' } }), { kind: 'preparing' }, { lost: true })
  assert.deepEqual([...new Set(lost.map((item) => item.disabled))], ['Lost contact'])
})

test('Logs is there only for a surface that can show them: after External Viewer, busy included', () => {
  const onLogs = () => {}
  assert.ok(!items().some((item) => item.id === 'logs'))
  const logs = (status: SpaceStatus, lost = false, over: Partial<Space> = {}) =>
    moreItems(space('app', { status, ...over }), ready, { onLogs, lost })
  assert.deepEqual(
    logs({ kind: 'running' }).map((item) => item.label),
    ['Open External Viewer', 'Logs', 'Restart', 'Suspend', 'Stop…', 'Reset…', 'Delete…']
  )
  const every: SpaceStatus[] = [
    { kind: 'running' },
    { kind: 'suspended', why: 'idle' },
    { kind: 'stopped' },
    { kind: 'failed', message: 'It broke.' },
    { kind: 'busy', op: 'creating' }
  ]
  for (const status of every) assert.equal(logs(status).find((item) => item.id === 'logs')!.disabled, null, status.kind)
  assert.equal(logs({ kind: 'running' }, true).find((item) => item.id === 'logs')!.disabled, 'Lost contact')
  const notReady = moreItems(space('app'), ready, { onLogs, ready: false })
  assert.equal(notReady.find((item) => item.id === 'logs')!.disabled, "pasokon isn't ready")
  assert.equal(logs({ kind: 'running' }, false, { can: { ...can, externalViewer: false } })[0]!.label, 'Logs')
})

test('while pasokon is not ready every item says so, and lost contact is said before that', () => {
  const stopped = space('app', { status: { kind: 'stopped' } })
  const reasons = (flags: { ready?: boolean; lost?: boolean }) => [...new Set(moreItems(stopped, { kind: 'preparing' }, flags).map((item) => item.disabled))]
  assert.deepEqual(reasons({ ready: false }), ["pasokon isn't ready"])
  assert.deepEqual(reasons({ ready: false, lost: true }), ['Lost contact'])
})

test('while a remote computer is starting, the reason says Connecting…', () => {
  const starting = { status: { kind: 'busy', op: 'starting' }, backend: 'remote' } as const
  assert.deepEqual([...new Set(items(starting).map((item) => item.disabled))], ['Connecting…'])
})

const STATES: SpaceStatus[] = [
  { kind: 'running' },
  { kind: 'busy', op: 'starting' },
  { kind: 'failed', message: 'The computer is not answering.' }
]

test('a remote Space has only Remove… where that is offered, and no item where it is not', () => {
  const onLogs = () => {}
  for (const status of STATES) {
    const far = remoteSpace('far', { status })
    assert.deepEqual(moreItems(far, ready, { onLogs }).map((item) => item.label), ['Remove…'], status.kind)
    assert.deepEqual(moreItems(far, ready, { remove: false }), [], status.kind)
  }
})

test('what a remote Space can do still decides the external viewer, Suspend and Reset', () => {
  assert.deepEqual(
    moreItems(space('far', { backend: 'remote' }), ready, { onLogs: () => {} }).map((item) => item.id),
    ['external', 'suspend', 'reset', 'delete']
  )
})
