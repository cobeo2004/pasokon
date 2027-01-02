import { assert, test } from 'orca/testing'
import type { Snapshot, Space } from '../../../protocol.ts'
import { agentLease, askingLease, humanLease, snapshot, space } from '../../testing/snapshots.ts'
import { isRoomError, isRoomOp, noRoomModel, offeredOp, overtaken, type Refusal, type RoomOp } from './no-room-model.ts'

const full = { code: 'space_limit_reached' as const, message: 'Too many.' }
const short = { code: 'not_enough_memory' as const, message: 'This needs 2 GB more memory.' }
const paused = { kind: 'suspended', why: 'person' } as const
const off = { kind: 'stopped' } as const

const run = (error: Refusal['error'] = full, over: { spaceId?: string; op?: RoomOp } = {}): Refusal => ({
  kind: 'run',
  spaceId: 'app',
  op: 'start',
  error,
  ...over
})
const startOne = (error: Refusal['error'] = full): Refusal => ({
  kind: 'start-one',
  workspace: { id: 'ws-app', name: 'app' },
  again: async () => ({ ok: true as const, value: null }),
  error
})
const form = (error: Refusal['error'] = full): Refusal => ({ kind: 'form', error })

const at = (spaces: Space[], over: Partial<Snapshot> = {}) =>
  snapshot(1, { spaces, running: { count: 3, max: 3 }, ...over })
const nothing = { lost: false, pending: new Set<string>(), failures: new Map<string, string>(), repeating: false, repeatRefused: null }
const model = (refusal: Refusal, spaces: Space[], over: Partial<Parameters<typeof noRoomModel>[0]> = {}) =>
  noRoomModel({ refusal, snapshot: at(spaces), ...nothing, ...over })

const everything = [
  space('app', { status: off }),
  space('c-bot', { name: 'bot', lease: { owner: 'agent', epoch: 1, agent: { label: 'Claude', lastActionAt: 0 } } }),
  space('a-web', { name: 'web', lease: humanLease(), can: { ...space('x').can, suspend: false } }),
  space('paused', { status: paused }),
  space('halted', { status: off }),
  space('far', { backend: 'remote' }),
  space('busy', { status: { kind: 'busy', op: 'starting' } }),
  space('broken', { status: { kind: 'failed', message: 'x' } })
]

test('only the limit and memory are about room', () => {
  assert.deepEqual([isRoomError('space_limit_reached'), isRoomError('not_enough_memory')], [true, true])
  assert.deepEqual([isRoomError('space_busy'), isRoomError('backend_failed')], [false, false])
})

test('at the limit: the running computers, each with Suspend, or Stop… where it cannot', () => {
  const shown = model(run(), everything)
  assert.equal(shown.heading, '3 computers are already running.')
  assert.equal(shown.lead, null)
  assert.equal(shown.tail, 'You can raise the limit in Settings → Plugins.')
  assert.deepEqual(
    shown.rows.map((row) => [row.name, row.label, row.act, row.who]),
    [
      ['bot', 'Suspend', 'suspend', 'Claude is in control'],
      ['web', 'Stop…', 'stop', "You're in control"]
    ]
  )
  assert.equal(noRoomModel({ refusal: run(), snapshot: at([], { running: { count: 1, max: 1 } }), ...nothing }).heading, '1 computer is already running.')
})

test('short of memory: the message, then running and paused computers, each with Stop…', () => {
  const shown = model(run(short), everything)
  assert.equal(shown.heading, 'This needs 2 GB more memory.')
  assert.equal(shown.lead, 'Stopping one frees its memory. Its files are kept, but open apps close.')
  assert.equal(shown.tail, null)
  assert.deepEqual(
    shown.rows.map((row) => [row.name, row.label, row.who]),
    [
      ['bot', 'Stop…', 'Claude is in control'],
      ['paused', 'Stop…', null],
      ['web', 'Stop…', "You're in control"]
    ]
  )
})

test('the refused computer is not offered for stopping, and an asking agent is named', () => {
  const asks = space('z', { lease: askingLease() })
  const shown = model(run(short, { spaceId: 'paused', op: 'resume' }), [...everything, asks])
  assert.deepEqual(shown.rows.map((row) => row.name), ['bot', 'web', 'z'])
  assert.equal(shown.rows.at(-1)!.who, 'Claude needs you')
  assert.equal(model(run(), [space('idle', { lease: agentLease() })]).rows[0]!.who, null)
})

test('the button that tries again is named for what was refused; the form has a sentence instead', () => {
  const label = (refusal: Refusal) => model(refusal, everything).repeat?.label
  assert.equal(label(run()), 'Start app')
  assert.equal(label(run(full, { op: 'resume', spaceId: 'paused' })), 'Resume paused')
  assert.equal(label(startOne()), 'Start app')
  const shown = model(form(), everything)
  assert.deepEqual([shown.repeat, shown.note], [null, 'Then press Create again.'])
  assert.equal(model(run(), everything).note, null)
})

test('starting, resuming, restarting and resetting can be refused for room; nothing else can', () => {
  const ops = ['start', 'resume', 'restart', 'reset', 'suspend', 'stop', 'delete', 'keep'] as const
  assert.deepEqual(ops.filter(isRoomOp), ['start', 'resume', 'restart', 'reset'])
})

test('Restart and Reset are tried again under their own names, Reset as something that asks', () => {
  const label = (op: RoomOp) => model(run(short, { op, spaceId: 'broken' }), everything).repeat?.label
  assert.deepEqual([label('restart'), label('reset')], ['Restart broken', 'Reset broken…'])
})

test('a running computer that was refused takes its own place, so it does not wait for one more', () => {
  const again = (count: number) =>
    noRoomModel({ refusal: run(full, { op: 'restart', spaceId: 'c-bot' }), snapshot: at(everything, { running: { count, max: 3 } }), ...nothing }).repeat!
  assert.deepEqual([again(3).disabled, again(4).disabled], [false, true])
})

test('at the limit it waits for a place; for memory it can be tried at once', () => {
  const repeat = (refusal: Refusal, count: number) =>
    noRoomModel({ refusal, snapshot: at(everything, { running: { count, max: 3 } }), ...nothing }).repeat!
  assert.equal(repeat(run(), 3).disabled, true)
  assert.equal(repeat(run(), 2).disabled, false)
  assert.equal(repeat(run(short), 3).disabled, false)
})

test('nothing can be pressed without contact, and a row or the button is off while unanswered', () => {
  const lost = model(run(short), everything, { lost: true })
  assert.deepEqual(
    [lost.rows.every((row) => row.disabled), lost.repeat!.disabled, lost.close.disabled],
    [true, true, true]
  )
  const shown = model(run(short), everything, { pending: new Set(['paused']), repeating: true })
  assert.deepEqual(shown.rows.map((row) => row.disabled), [false, true, false])
  assert.deepEqual([shown.repeat!.disabled, shown.close.disabled], [true, false])
  const blocked = noRoomModel({ refusal: run(short), snapshot: at(everything, { health: { state: 'blocked', checks: [] } }), ...nothing })
  assert.equal(blocked.repeat!.disabled, true)
})

test('a refusal shows under its row, and under the button that tries again', () => {
  const shown = model(run(short), everything, { failures: new Map([['paused', 'It would not stop.']]), repeatRefused: 'No.' })
  assert.deepEqual(shown.rows.map((row) => row.failure), [null, 'It would not stop.', null])
  assert.equal(shown.repeat!.refused, 'No.')
})

test('Restart and Reset of a running computer stay until it has gone down and come back', () => {
  for (const op of ['restart', 'reset'] as const) {
    const refusal = run(short, { op })
    assert.equal(overtaken(refusal, at([space('app')])), false, op)
    assert.equal(overtaken(refusal, at([space('app')]), true), true, op)
    assert.equal(overtaken(refusal, at([space('app', { status: off })]), true), false, op)
    assert.equal(overtaken(refusal, at([])), true, op)
  }
})

test('it is over when the refused computer is gone or runs, or its workspace has one', () => {
  const over = (refusal: Refusal, spaces: Space[]) => overtaken(refusal, at(spaces))
  assert.equal(over(run(), []), true)
  assert.equal(over(run(), [space('app')]), true)
  for (const status of [off, paused, { kind: 'busy', op: 'starting' } as const, { kind: 'failed', message: 'x' } as const]) {
    assert.equal(over(run(), [space('app', { status })]), false, status.kind)
  }
  const bound = space('new', { workspace: { id: 'ws-app', name: 'app' } })
  assert.equal(over(startOne(), [space('app')]), false)
  assert.equal(over(startOne(), [bound]), true)
  assert.equal(over(form(), []), false)
})

const STATUSES: Record<string, Space['status']> = {
  running: { kind: 'running' },
  suspended: paused,
  stopped: off,
  busy: { kind: 'busy', op: 'stopping' },
  failed: { kind: 'failed', message: 'x' }
}
/** For each status, what is offered where Start, Resume, Restart and Reset were refused. */
const OFFERED: Record<string, readonly RoomOp[]> = {
  running: ['start', 'resume', 'restart', 'reset'],
  suspended: ['resume', 'resume', 'resume', 'reset'],
  stopped: ['start', 'start', 'start', 'reset'],
  busy: ['start', 'resume', 'restart', 'reset'],
  failed: ['restart', 'restart', 'restart', 'reset']
}
const LABELS: Record<RoomOp, string> = { start: 'Start app', resume: 'Resume app', restart: 'Restart app', reset: 'Reset app…' }

test('the button that tries again offers what brings the computer up as it is now', () => {
  for (const [status, offered] of Object.entries(OFFERED)) {
    for (const [i, asked] of (['start', 'resume', 'restart', 'reset'] as const).entries()) {
      const what = `${asked} refused, now ${status}`
      assert.equal(offeredOp(asked, STATUSES[status]!.kind, 'docker'), offered[i], what)
      const spaces = [space('app', { status: STATUSES[status]! })]
      const shown = noRoomModel({ refusal: run(short, { op: asked }), snapshot: at(spaces, { running: { count: 0, max: 3 } }), ...nothing })
      assert.deepEqual([shown.repeat!.label, shown.repeat!.disabled], [LABELS[offered[i]!], status === 'busy'], what)
    }
  }
})

test('a remote computer is never offered Restart: what is offered reads Connect again and sends start', () => {
  for (const status of ['running', 'busy', 'failed']) {
    for (const asked of ['start', 'resume', 'restart'] as const) {
      const what = `${asked} refused, now ${status}`
      assert.equal(offeredOp(asked, STATUSES[status]!.kind, 'remote'), 'start', what)
      const spaces = [space('app', { backend: 'remote', status: STATUSES[status]! })]
      const shown = noRoomModel({ refusal: run(short, { op: asked }), snapshot: at(spaces, { running: { count: 0, max: 3 } }), ...nothing })
      assert.equal(shown.repeat!.label, 'Connect again', what)
    }
  }
})

test('it is off for a computer that has gone, and Reset for one that cannot be reset', () => {
  assert.equal(model(run(short), []).repeat!.disabled, true)
  const kept = space('app', { status: off, can: { ...space('x').can, reset: false } })
  assert.equal(model(run(short, { op: 'reset' }), [kept], { snapshot: at([kept], { running: { count: 0, max: 3 } }) }).repeat!.disabled, true)
  assert.equal(model(run(short, { op: 'start' }), [kept], { snapshot: at([kept], { running: { count: 0, max: 3 } }) }).repeat!.disabled, false)
})
