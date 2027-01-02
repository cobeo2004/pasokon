import { assert, test } from 'orca/testing'
import type { SpaceStatus } from '../../../protocol.ts'
import type { ViewerState } from '../../core/viewer/viewer.ts'
import { agentLease, humanLease, remoteSpace, space } from '../../testing/snapshots.ts'
import { canTake, pictureModel } from './screen-model.ts'

const at = { spaceId: 'app' }
const live: ViewerState = { kind: 'live', ...at }

function model(over: Partial<Parameters<typeof pictureModel>[0]> = {}, status?: SpaceStatus) {
  const shown = pictureModel({
    space: space('app', status ? { status } : {}),
    viewer: live,
    lost: false,
    health: 'ok',
    kind: 'panel',
    idleMinutes: 30,
    pending: null,
    hasLogs: true,
    ...over
  })
  return { ...shown, buttons: shown.actions.map((action) => action.label) }
}

test('a live picture says nothing', () => {
  assert.deepEqual(model(), { text: null, detail: null, actions: [], buttons: [] })
})

test('each Space that is not running, with its buttons, whatever the viewer says', () => {
  const viewer: ViewerState = { kind: 'ended', why: 'space_stopped', message: 'gone', ...at }
  const of = (status: SpaceStatus) => model({ viewer }, status)
  assert.match(of({ kind: 'suspended', why: 'idle' }).text!, /^Paused after 30 minutes without use\./)
  assert.deepEqual(of({ kind: 'suspended', why: 'idle' }).buttons, ['Resume', 'Stop'])
  assert.match(of({ kind: 'suspended', why: 'person' }).text!, /^Paused\./)
  assert.deepEqual(of({ kind: 'suspended', why: 'person' }).buttons, ['Resume', 'Stop'])
  assert.equal(of({ kind: 'stopped' }).text, 'This computer is off. Its files are kept.')
  assert.deepEqual(of({ kind: 'stopped' }).buttons, ['Start'])
  assert.deepEqual([of({ kind: 'busy', op: 'resetting' }).text, of({ kind: 'busy', op: 'resetting' }).buttons], ['Resetting…', []])
  const failed = { kind: 'failed', message: 'The desktop stopped.' } as const
  assert.deepEqual([of(failed).text, of(failed).buttons], ['The desktop stopped.', ['Restart', 'Logs']])
  assert.deepEqual(model({ hasLogs: false }, failed).buttons, ['Restart'])
})

test('a pressed button shows its busy text and takes no other press', () => {
  const shown = model({ pending: 'resume' }, { kind: 'suspended', why: 'person' })
  assert.deepEqual(shown.actions, [
    { id: 'resume', label: 'Resuming…', disabled: true },
    { id: 'stop', label: 'Stop', disabled: true }
  ])
})

test('a running Space whose picture is elsewhere, failed or coming', () => {
  const displaced: ViewerState = { kind: 'ended', why: 'displaced', message: 'x', ...at }
  assert.deepEqual([model({ viewer: displaced }).text, model({ viewer: displaced }).buttons], ['Live in the full tab', ['Show here']])
  assert.equal(model({ viewer: displaced, kind: 'tab' }).text, 'Live in another view')
  const failed: ViewerState = { kind: 'failed', message: 'The stream did not start.', ...at }
  const shown = model({ viewer: failed })
  assert.deepEqual([shown.text, shown.detail, shown.buttons], ["Can't show the desktop right now.", 'The stream did not start.', ['Try again']])
  assert.deepEqual(model({ viewer: { kind: 'connecting', stalled: false, ...at } }).text, 'Connecting to the desktop…')
})

test('lost contact covers everything, with no buttons', () => {
  const shown = model({ lost: true }, { kind: 'stopped' })
  assert.deepEqual([shown.text, shown.buttons], ['Lost contact with pasokon. Trying again…', []])
})

test('while pasokon is not ready it says so, over any picture or status, with no buttons', () => {
  const blocked = { text: "pasokon isn't ready yet", detail: 'Open pasokon in the sidebar to fix it.', actions: [], buttons: [] }
  const checking = { text: 'Checking…', detail: null, actions: [], buttons: [] }
  for (const status of [{ kind: 'running' }, { kind: 'stopped' }, { kind: 'suspended', why: 'idle' }] as SpaceStatus[]) {
    assert.deepEqual(model({ health: 'blocked' }, status), blocked)
    assert.deepEqual(model({ health: 'checking' }, status), checking)
  }
  const displaced: ViewerState = { kind: 'ended', why: 'displaced', message: 'x', ...at }
  assert.deepEqual(model({ health: 'blocked', viewer: displaced }), blocked)
  // Lost contact comes first: what was wrong is from a Snapshot that may no longer be true.
  assert.equal(model({ health: 'blocked', lost: true }).text, 'Lost contact with pasokon. Trying again…')
})

test('with no Space there is nothing to say', () => {
  assert.equal(model({ space: null }).text, null)
})

test('a press takes control only of a live picture someone else holds', () => {
  const of = (over: Partial<Parameters<typeof canTake>[0]> = {}) =>
    canTake({ space: space('app', { lease: agentLease() }), viewer: live, lost: false, health: 'ok', busy: null, ...over })
  assert.equal(of(), true)
  assert.equal(of({ space: space('app', { lease: humanLease() }) }), false)
  assert.equal(of({ viewer: { kind: 'connecting', stalled: false, ...at } }), false)
  assert.equal(of({ viewer: { kind: 'ended', why: 'displaced', message: '', ...at } }), false)
  assert.equal(of({ lost: true }), false)
  // The box that says so lies over the picture, so a hint to click it would be wrong.
  assert.equal(of({ health: 'blocked' }), false)
  assert.equal(of({ health: 'checking' }), false)
  assert.equal(of({ health: null }), false)
  assert.equal(of({ busy: 'taking' }), false)
  assert.equal(of({ space: space('app', { status: { kind: 'stopped' } }) }), false)
  assert.equal(of({ space: null }), false)
})

test('a remote computer that is starting is connecting over its picture', () => {
  const far = space('app', { backend: 'remote', status: { kind: 'busy', op: 'starting' } })
  assert.deepEqual([model({ space: far }).text, model({ space: far }).buttons], ['Connecting…', []])
})

test('a remote computer that failed offers only Connect again, which is a start', () => {
  const far = remoteSpace('app', { status: { kind: 'failed', message: 'The computer is not answering.' } })
  for (const hasLogs of [true, false]) {
    const shown = model({ space: far, hasLogs })
    assert.equal(shown.text, 'The computer is not answering.')
    assert.deepEqual(shown.actions, [{ id: 'start', label: 'Connect again', disabled: false }])
  }
  assert.deepEqual(model({ space: far, pending: 'start' }).actions, [{ id: 'start', label: 'Connecting…', disabled: true }])
})
