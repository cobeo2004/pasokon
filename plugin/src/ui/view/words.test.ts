import { assert, test } from 'orca/testing'
import type { SpaceOp, SpaceStatus } from '../../protocol.ts'
import type { ViewerState } from '../core/viewer/viewer.ts'
import { agentLease, askingLease, humanLease, space } from '../testing/snapshots.ts'
import {
  busyText,
  confirmText,
  EXTERNAL_CLOSES,
  idleText,
  LEAVE_HINT,
  leaseText,
  LOST,
  NOTE_LABEL,
  pasteNotice,
  statusText,
  TAKE_HINT,
  TAKING,
  viewerText,
  waitsUntil
} from './words.ts'

test('each SpaceStatus says what the plan says, and running says nothing', () => {
  const of = (status: SpaceStatus, idle: number | null) => statusText({ backend: 'docker', status }, idle)
  assert.equal(of({ kind: 'running' }, 30), null)
  assert.equal(
    of({ kind: 'suspended', why: 'idle' }, 30),
    'Paused after 30 minutes without use. Apps stay open and it still uses memory.'
  )
  assert.equal(of({ kind: 'suspended', why: 'person' }, 30), 'Paused. Apps stay open and it still uses memory.')
  assert.equal(of({ kind: 'stopped' }, null), 'This computer is off. Its files are kept.')
  assert.equal(of({ kind: 'busy', op: 'creating' }, null), 'Creating…')
  assert.equal(of({ kind: 'failed', message: 'The desktop stopped.' }, null), 'The desktop stopped.')
})

test('the idle time comes from the setting, and is not named without one', () => {
  assert.equal(idleText(1), 'Paused after 1 minute without use. Apps stay open and it still uses memory.')
  assert.equal(idleText(45), 'Paused after 45 minutes without use. Apps stay open and it still uses memory.')
  assert.equal(idleText(null), 'Paused after a while without use. Apps stay open and it still uses memory.')
})

test('every operation has a busy text', () => {
  const ops: SpaceOp[] = ['creating', 'starting', 'restarting', 'suspending', 'resuming', 'stopping', 'resetting', 'deleting']
  const usual = ['Creating…', 'Starting…', 'Restarting…', 'Suspending…', 'Resuming…', 'Stopping…', 'Resetting…', 'Deleting…']
  for (const backend of ['docker', 'lume'] as const) assert.deepEqual(ops.map((op) => busyText(op, backend)), usual, backend)
  // pasokon does not start a remote computer: it connects to one that is on.
  assert.deepEqual(
    ops.map((op) => busyText(op, 'remote')),
    usual.map((word) => (word === 'Starting…' ? 'Connecting…' : word))
  )
})

test('a remote computer that is starting is being connected to, over its picture too', () => {
  const starting = { kind: 'busy', op: 'starting' } as const
  assert.equal(statusText({ backend: 'remote', status: starting }, null), 'Connecting…')
  assert.equal(statusText({ backend: 'docker', status: starting }, null), 'Starting…')
})

test('what the picture says while the viewer is not showing', () => {
  const at = { spaceId: 'app' }
  const say = (state: ViewerState, kind: 'panel' | 'tab' = 'panel') => viewerText(state, kind)
  assert.equal(say({ kind: 'live', ...at }), null)
  assert.equal(say({ kind: 'closed' }), 'Connecting to the desktop…')
  assert.equal(say({ kind: 'connecting', stalled: false, ...at }), 'Connecting to the desktop…')
  assert.equal(say({ kind: 'connecting', stalled: true, ...at }), 'The picture has stopped. Reconnecting…')
  assert.equal(say({ kind: 'failed', message: 'x', ...at }), "Can't show the desktop right now.")
  const ended = (why: 'displaced' | 'timed_out' | 'sidecar_lost') =>
    ({ kind: 'ended', why, message: 'pasokon stopped answering.', ...at }) as const
  assert.equal(say(ended('displaced')), 'Live in the full tab')
  assert.equal(say(ended('displaced'), 'tab'), 'Live in another view')
  assert.equal(say(ended('timed_out')), 'Connecting to the desktop…')
  assert.equal(say(ended('sidecar_lost')), 'pasokon stopped answering.')
})

test('each row of the takeover table', () => {
  assert.equal(leaseText(agentLease()), 'No agent active')
  assert.equal(leaseText({ owner: 'agent', epoch: 1, agent: { label: 'Claude', lastActionAt: 0 } }), 'Claude is in control')
  assert.equal(leaseText(askingLease()), 'Claude needs you')
  assert.equal(leaseText(humanLease()), "You're in control")
  const asked = (waiting: boolean) =>
    leaseText({ owner: 'human', epoch: 3, since: 0, request: { agentLabel: 'Claude', reason: 'Sign in', waiting } })
  assert.equal(asked(true), "You're in control. Claude asked: Sign in")
  assert.equal(asked(false), "You're in control. Claude stopped waiting")
})

test('the time a request waits until is shown in the reader locale', () => {
  const at = new Date(2026, 11, 30, 14, 35).getTime()
  assert.equal(waitsUntil(at, 'en-GB'), 'Waits until 14:35')
  assert.match(waitsUntil(at, 'en-US'), /^Waits until 2:35\sPM$/)
  assert.match(waitsUntil(at, 'not a locale'), /^Waits until /)
})

test('the paste notice names where Send my clipboard is', () => {
  assert.equal(
    pasteNotice('tab'),
    "That pasted this computer's clipboard. To paste from your Mac, use Send my clipboard."
  )
  assert.equal(
    pasteNotice('panel'),
    "That pasted this computer's clipboard. To paste from your Mac, open the full tab and use Send my clipboard."
  )
})

test('the confirmations', () => {
  const app = space('app', { name: 'app' })
  assert.deepEqual(confirmText('stop', app), {
    question: 'Stop app? Its files are kept, but open apps close and unsaved work is lost.',
    yes: 'Stop'
  })
  assert.deepEqual(confirmText('reset', app), {
    question: 'Reset app? Everything on it is erased and it starts fresh.',
    yes: 'Reset'
  })
  assert.deepEqual(confirmText('delete', app), { question: 'Delete app? Its files are gone for good.', yes: 'Delete' })
  assert.deepEqual(confirmText('delete', space('far', { backend: 'remote' })), {
    question: 'This removes it from pasokon. The remote computer keeps running.',
    yes: 'Remove'
  })
  assert.deepEqual(confirmText('deleteOrphan'), {
    question: 'Delete this leftover computer? Its files are gone for good.',
    yes: 'Delete'
  })
})

test('the sentences around the strip and the picture', () => {
  assert.equal(TAKING, 'Taking control…')
  assert.equal(TAKE_HINT, 'Click to take control')
  assert.equal(LEAVE_HINT, "Agents can't click or type until you hand back. Press Control+Option to leave the desktop.")
  assert.equal(LOST, 'Lost contact with pasokon. Trying again…')
  assert.equal(EXTERNAL_CLOSES, 'This also closes the external viewer.')
  assert.equal(NOTE_LABEL, 'Note for the agent (optional)')
})
