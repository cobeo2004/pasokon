import { assert, test } from 'orca/testing'
import type { Snapshot, SpaceStatus } from '../../../protocol.ts'
import { askingLease, humanLease, snapshot, space } from '../../testing/snapshots.ts'
import { NO_SELECTION, pickSpace, selectSpace, type Selection } from './selection.ts'

const focused = { id: 'w1', name: 'one', local: true }
const mine = space('mine', { workspace: { id: 'w1', name: 'one' }, status: { kind: 'stopped' } })
const asking = space('asking', { lease: askingLease() })
const running = space('running')
const off = space('off', { status: { kind: 'stopped' } })
const shown = (spaces: Snapshot['spaces'], over: Partial<Snapshot> = {}, selection = NO_SELECTION) =>
  selectSpace(snapshot(1, { spaces, focused, ...over }), selection).shownId

test("which Space shows: the focused workspace's, then one that needs a person, then a running one", () => {
  assert.equal(shown([off, running, asking, mine]), 'mine')
  assert.equal(shown([off, running, asking]), 'asking')
  assert.equal(shown([off, running]), 'running')
  assert.equal(shown([off]), null)
  assert.equal(shown([]), null)
  assert.equal(shown([off, running, mine], { focused: null }), 'running')
})

test('the picked Space shows until the focused workspace changes', () => {
  const spaces = [mine, running, off]
  const here = snapshot(1, { spaces, focused })
  const picked = selectSpace(here, pickSpace(here, 'off'))
  assert.equal(picked.shownId, 'off')
  const elsewhere = selectSpace(snapshot(2, { spaces, focused: { ...focused, id: 'w2' } }), picked)
  assert.equal(elsewhere.shownId, 'running')
  assert.equal(selectSpace(here, elsewhere).shownId, 'mine', 'the pick does not come back')
})

test('a picked Space that is gone falls back to the rules', () => {
  const here = snapshot(1, { spaces: [mine, off], focused })
  const picked = pickSpace(here, 'off')
  assert.equal(selectSpace(snapshot(2, { spaces: [mine], focused }), picked).shownId, 'mine')
})

test('the shown Space never changes by itself while the person controls it', () => {
  const controlled = space('held', { lease: humanLease() })
  const spaces = [controlled, asking, running, mine]
  const start = { shownId: 'held', focusedId: 'w1', picked: false }
  assert.equal(shown(spaces, {}, start), 'held')
  assert.equal(shown(spaces, { focused: { ...focused, id: 'w2' } }, start), 'held')
  // handed back: the rules apply again
  assert.equal(shown([space('held'), asking, mine], {}, start), 'mine')
})

test('a picked Space the person controls stays after the focused workspace changes', () => {
  const controlled = space('held', { lease: humanLease() })
  const here = snapshot(1, { spaces: [controlled, mine], focused })
  const picked = selectSpace(here, pickSpace(here, 'held'))
  const moved = selectSpace(snapshot(2, { spaces: [controlled, mine], focused: { ...focused, id: 'w2' } }), picked)
  assert.equal(moved.shownId, 'held')
})

test('the person can still pick another Space while controlling one', () => {
  const controlled = space('held', { lease: humanLease() })
  const here = snapshot(1, { spaces: [controlled, asking], focused: null })
  assert.equal(selectSpace(here, { shownId: 'held', focusedId: null, picked: false }).shownId, 'held')
  assert.equal(selectSpace(here, pickSpace(here, 'asking')).shownId, 'asking')
})

test('a controlled Space that is deleted is let go', () => {
  assert.equal(shown([running], {}, { shownId: 'held', focusedId: 'w1', picked: false }), 'running')
})

const notRunning: SpaceStatus[] = [
  { kind: 'busy', op: 'suspending' },
  { kind: 'suspended', why: 'person' },
  { kind: 'busy', op: 'stopping' },
  { kind: 'stopped' },
  { kind: 'failed', message: 'It broke.' }
]

/** A panel on a computer of no focused workspace, which `w1` has none of. */
const onShow = () => {
  const first = selectSpace(snapshot(1, { spaces: [space('other')], focused }), NO_SELECTION)
  assert.equal(first.shownId, 'other')
  return first
}
const next = (selection: Selection, spaces: Snapshot['spaces'], over: Partial<Snapshot> = {}) =>
  selectSpace(snapshot(2, { spaces, focused, ...over }), selection)

// Another one starting to run, or asking for a person, does not take its place: the Needs you row
// names the one that asks.
test('the computer on show stays on show when it pauses, stops or fails, though nothing else keeps it there', () => {
  for (const status of notRunning) {
    const spaces = [space('other', { status }), running, asking]
    const after = next(onShow(), spaces)
    assert.equal(after.shownId, 'other', status.kind)
    assert.equal(next(after, spaces).shownId, 'other', 'it stays for the next Snapshot too')
  }
})

test("the focused workspace getting its own computer takes the other's place", () => {
  const paused = space('other', { status: { kind: 'suspended', why: 'person' } })
  assert.equal(next(onShow(), [paused, mine]).shownId, 'mine')
})

test('the focused workspace changing lets the computer on show go', () => {
  const paused = space('other', { status: { kind: 'suspended', why: 'person' } })
  const moved = next(onShow(), [paused, running], { focused: { ...focused, id: 'w2' } })
  assert.deepEqual([moved.shownId, moved.focusedId], ['running', 'w2'])
})

test('a computer on show that is deleted is let go', () => {
  assert.equal(next(onShow(), [running]).shownId, 'running')
})

test('a computer handed back stays on show while the focused workspace is the same', () => {
  const held = next({ shownId: 'other', focusedId: 'w1', picked: false }, [space('other', { lease: humanLease() }), running])
  assert.equal(held.shownId, 'other')
  const back = next(held, [space('other', { status: { kind: 'stopped' } }), running])
  assert.equal(back.shownId, 'other')
})

test('every answer remembers the focused workspace it was given under', () => {
  assert.deepEqual(next(NO_SELECTION, []), { shownId: null, focusedId: 'w1', picked: false })
  const here = snapshot(1, { spaces: [mine], focused })
  assert.deepEqual(pickSpace(here, 'mine'), { shownId: 'mine', focusedId: 'w1', picked: true })
  assert.deepEqual(selectSpace(here, pickSpace(here, 'mine')), { shownId: 'mine', focusedId: 'w1', picked: true })
})
