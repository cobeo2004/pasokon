import { assert, test } from 'orca/testing'
import type { Snapshot } from '../../../protocol.ts'
import { askingLease, humanLease, snapshot, space } from '../../testing/snapshots.ts'
import { NO_SELECTION, pickSpace, selectSpace } from './store.ts'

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
  const start = { shownId: 'held', picked: null }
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
  assert.equal(selectSpace(here, { shownId: 'held', picked: null }).shownId, 'held')
  assert.equal(selectSpace(here, pickSpace(here, 'asking')).shownId, 'asking')
})

test('a controlled Space that is deleted is let go', () => {
  assert.equal(shown([running], {}, { shownId: 'held', picked: null }), 'running')
})
