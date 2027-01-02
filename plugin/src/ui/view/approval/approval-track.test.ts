import { assert, test } from 'orca/testing'
import type { Approval, Lease, Snapshot } from '../../../protocol.ts'
import { agentLease, approval, askingLease, humanLease, snapshot, space, vault } from '../../testing/snapshots.ts'
import { answered, look, newTrack, over, waiting, type Track } from './approval-track.ts'

const shown = (approvals: Approval[], lease: Lease = agentLease(), rev = 1): Snapshot =>
  snapshot(rev, { spaces: [space('app', { lease }), space('docs')], vault: vault({ approvals }) })

type Looked = { now?: number; lost?: boolean; answering?: string | null }
const see = (track: Track, held: Snapshot | null, { now = 5_000, lost = false, answering = null }: Looked = {}) =>
  look(track, { snapshot: held, now, lost, answering })

const a = approval({ id: 'a', askedAt: 100 })
const b = approval({ id: 'b', askedAt: 200, spaceId: 'docs' })

test('the one asked first is on show, and of two asked at once the lower id', () => {
  const ids = (list: Approval[]) => waiting(shown(list), new Set()).map((one) => one.id)
  assert.deepEqual(ids([b, a]), ['a', 'b'])
  assert.deepEqual(ids([approval({ id: 'z' }), approval({ id: 'm' })]), ['m', 'z'])
  assert.equal(see(newTrack(), shown([b, a])).on!.id, 'a')
  assert.deepEqual(waiting(null, new Set()), [])
  assert.deepEqual(waiting(snapshot(1), new Set()), [], 'a pasokon with no vault')
})

test('one that is gone with no answer of ours says that it ended, for 4 s', () => {
  const first = see(newTrack(), shown([a]))
  const gone = see(first, shown([]), { now: 10_000 })
  assert.equal(gone.on, null)
  assert.deepEqual(gone.ended, { line: 'That question has ended.', until: 14_000 })
  assert.equal(see(gone, shown([]), { now: 13_999 }).ended?.line, 'That question has ended.')
  assert.equal(see(gone, shown([]), { now: 14_000 }).ended, null)
})

test('it says that the person took control, or that the time was up', () => {
  const line = (lease: Lease, now: number) => see(see(newTrack(), shown([a])), shown([], lease), { now }).ended!.line
  assert.equal(line(humanLease(), 5_000), 'You took control, so that question has ended.')
  assert.equal(line(humanLease(), 900_000), 'You took control, so that question has ended.')
  assert.equal(line(agentLease(), 899_999), 'That question has ended.')
  assert.equal(line(agentLease(), 900_000), 'That question has ended. Its time was up.')
  assert.equal(line(askingLease(), 5_000), 'That question has ended.', 'only asked for, not taken')
})

test('the next waiting one is on show at once, with the line', () => {
  const next = see(see(newTrack(), shown([a, b])), shown([b]))
  assert.equal(next.on!.id, 'b')
  assert.equal(next.ended!.line, 'That question has ended.')
})

test('one that was never on show ends without a word', () => {
  const held = see(see(newTrack(), shown([a, b])), shown([a]))
  assert.deepEqual([held.on!.id, held.ended], ['a', null])
})

test('an answered one is gone for us, though the Snapshot still has it, and says nothing', () => {
  const held = answered(see(newTrack(), shown([a, b])), 'a')
  const next = see(held, shown([a, b]))
  assert.deepEqual([next.on!.id, next.ended], ['b', null])
  const later = see(next, shown([b]))
  assert.deepEqual([later.on!.id, later.ended], ['b', null])
})

test('one that had ended before our answer says so, and is not shown again', () => {
  const held = see(newTrack(), shown([a, b]))
  const told = over(held, a, shown([a, b], humanLease()), 5_000)
  assert.deepEqual(told.ended, { line: 'You took control, so that question has ended.', until: 9_000 })
  const next = see(told, shown([a, b]))
  assert.equal(next.on!.id, 'b')
  assert.equal(next.ended!.line, 'You took control, so that question has ended.')
})

test('one whose answer is on its way stays on show, gone or not, until the answer', () => {
  const held = see(newTrack(), shown([a]))
  const waitingFor = see(held, shown([b]), { answering: 'a' })
  assert.deepEqual([waitingFor.on!.id, waitingFor.ended], ['a', null])
  const yes = see(answered(waitingFor, 'a'), shown([b]))
  assert.deepEqual([yes.on!.id, yes.ended], ['b', null])
  const refused = see(waitingFor, shown([b]))
  assert.deepEqual([refused.on!.id, refused.ended?.line], ['b', 'That question has ended.'])
})

test('an earlier one that appears while an answer is on its way does not take its place', () => {
  const held = see(newTrack(), shown([b]))
  assert.equal(see(held, shown([a, b]), { answering: 'b' }).on!.id, 'b')
  assert.equal(see(held, shown([a, b])).on!.id, 'a')
})

test('what came and went in a pause of contact says nothing', () => {
  const held = see(newTrack(), shown([a]))
  const lost = see(held, shown([a]), { lost: true })
  assert.deepEqual([lost.on!.id, lost.ended], ['a', null])
  const posted = see(lost, shown([b]), { lost: true })
  assert.equal(posted.ended, null)
  const back = see(posted, shown([]))
  assert.deepEqual([back.on, back.ended], [null, null])
  const after = see(see(lost, shown([b])), shown([b]))
  assert.deepEqual([after.on!.id, after.ended], ['b', null])
})

test('and once contact is back, what ends is said again', () => {
  const back = see(see(see(newTrack(), shown([a]), { lost: true }), shown([a])), shown([]))
  assert.equal(back.ended!.line, 'That question has ended.')
})
