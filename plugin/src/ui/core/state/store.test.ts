import { assert, test } from 'orca/testing'
import type { Snapshot } from '../../../protocol.ts'
import { fakeClock, settle } from '../../testing/fake-clock.ts'
import { askingLease, humanLease, snapshot, space } from '../../testing/snapshots.ts'
import { createStore, NO_SELECTION, pickSpace, selectSpace, type Request } from './store.ts'

/** A state.get that a test answers by hand. */
function server() {
  const waiting: { resolve: (value: Snapshot) => void; reject: (error: Error) => void }[] = []
  const calls: string[] = []
  const request: Request = (name) => {
    calls.push(name)
    return new Promise((resolve, reject) => waiting.push({ resolve: resolve as (value: Snapshot) => void, reject }))
  }
  return {
    request,
    calls,
    async answer(value: Snapshot) {
      waiting.shift()!.resolve(value)
      await settle()
    },
    async refuse(error = new Error('gone')) {
      waiting.shift()!.reject(error)
      await settle()
    }
  }
}

function setUp() {
  const clock = fakeClock()
  const orca = server()
  let changes = 0
  const store = createStore({ request: orca.request, now: clock.now, setTimer: clock.setTimer, onChange: () => changes++ })
  return { clock, orca, store, changes: () => changes }
}

test('refresh loads the Snapshot', async () => {
  const { orca, store, changes } = setUp()
  const before = store.snapshot // read apart: asserting on the getter would narrow its type
  assert.equal(before, null)
  void store.refresh()
  await orca.answer(snapshot(3))
  assert.equal(store.snapshot?.rev, 3)
  assert.equal(store.lost, false)
  assert.equal(changes(), 1)
  assert.deepEqual(orca.calls, ['state.get'])
})

test('an older Snapshot is ignored', () => {
  const { store } = setUp()
  store.apply(snapshot(5))
  store.apply(snapshot(4))
  assert.equal(store.snapshot?.rev, 5)
  store.apply(snapshot(6))
  assert.equal(store.snapshot?.rev, 6)
})

test('refresh runs one at a time', async () => {
  const { orca, store } = setUp()
  void store.refresh()
  void store.refresh()
  store.noteRev(9, 0)
  assert.equal(orca.calls.length, 1)
  await orca.answer(snapshot(9))
  void store.refresh()
  assert.equal(orca.calls.length, 2)
})

test('a higher rev means a post was missed, so it refetches', async () => {
  const { orca, store } = setUp()
  store.apply(snapshot(5))
  store.noteRev(5, 0)
  assert.equal(orca.calls.length, 0)
  store.noteRev(6, 0)
  assert.equal(orca.calls.length, 1)
  await orca.answer(snapshot(6))
  assert.equal(store.snapshot?.rev, 6)
})

test('a failed refresh keeps the old Snapshot and retries after 1, 2, 4, then every 8 s', async () => {
  const { clock, orca, store } = setUp()
  store.apply(snapshot(5))
  void store.refresh()
  await orca.refuse()
  assert.equal(store.lost, true)
  assert.equal(store.snapshot?.rev, 5)
  let calls = 1
  for (const wait of [1000, 2000, 4000, 8000, 8000]) {
    await clock.advance(wait - 1)
    assert.equal(orca.calls.length, calls, `early retry before ${wait} ms`)
    await clock.advance(1)
    calls++
    assert.equal(orca.calls.length, calls, `no retry after ${wait} ms`)
    await orca.refuse()
  }
})

test('a rate limit says nothing about contact, and the refresh goes again after the wait it names', async () => {
  const { clock, orca, store, changes } = setUp()
  const limited = (retryAfterMs?: number) => Object.assign(new Error('slow down'), { code: 'rate_limited', retryAfterMs })
  void store.refresh()
  await orca.refuse(limited(3000))
  assert.equal(store.lost, false)
  assert.equal(changes(), 0)
  await clock.advance(2999)
  assert.equal(orca.calls.length, 1)
  await clock.advance(1)
  assert.equal(orca.calls.length, 2)
  await orca.refuse()
  assert.equal(store.lost, true)
  await clock.advance(1000)
  await orca.refuse(limited())
  assert.equal(store.lost, true, 'nor does it say contact is back')
  await clock.advance(1000) // no wait named
  assert.equal(orca.calls.length, 4)
})

test('a success clears lost and starts the waits again from 1 s', async () => {
  const { clock, orca, store, changes } = setUp()
  void store.refresh()
  await orca.refuse()
  await clock.advance(1000)
  const before = changes()
  await orca.answer(snapshot(1))
  assert.equal(store.lost, false)
  assert.ok(changes() > before)
  void store.refresh()
  await orca.refuse()
  await clock.advance(1000)
  assert.equal(orca.calls.length, 4)
})

test('after stop nothing retries and a late answer is dropped', async () => {
  const { clock, orca, store } = setUp()
  void store.refresh()
  await orca.refuse()
  store.stop()
  await clock.advance(60_000)
  assert.equal(orca.calls.length, 1)
  assert.equal(clock.pending(), 0)
})

/** A store holding rev 100 that arrived at 10 s, and a moment after that. */
async function holding() {
  const f = setUp()
  await f.clock.advance(10_000)
  f.store.apply(snapshot(100))
  await f.clock.advance(500)
  return { ...f, after: f.clock.now() }
}

test('a lower rev from a heartbeat sent after the Snapshot arrived forces a refresh, the new baseline', async () => {
  const { orca, store, after, changes } = await holding()
  const before = changes()
  store.noteRev(3, after)
  assert.equal(orca.calls.length, 1)
  await orca.answer(snapshot(3))
  assert.equal(store.snapshot?.rev, 3)
  assert.ok(changes() > before)
  store.apply(snapshot(2))
  assert.equal(store.snapshot?.rev, 3, 'lower than the new baseline')
  store.apply(snapshot(4))
  assert.equal(store.snapshot?.rev, 4)
})

test('a lower rev from a heartbeat sent before the Snapshot arrived is only a late answer', async () => {
  const { orca, store } = await holding()
  store.noteRev(3, 9_000)
  store.noteRev(3, 10_000) // the same moment is not after
  assert.equal(orca.calls.length, 0)
})

test('a Snapshot posted during a forced refresh is compared with the answer, and the higher wins', async () => {
  for (const [posted, answered] of [[5, 4], [5, 6]] as const) {
    const { orca, store, after } = await holding()
    store.noteRev(3, after)
    store.apply(snapshot(posted))
    assert.equal(store.snapshot?.rev, 100, 'not judged against the old baseline')
    await orca.answer(snapshot(answered))
    assert.equal(store.snapshot?.rev, Math.max(posted, answered))
  }
})

test('in every other case a lower rev is still ignored', async () => {
  const { orca, store } = await holding()
  store.apply(snapshot(99))
  void store.refresh()
  await orca.answer(snapshot(8))
  store.noteRev(101, 0)
  await orca.answer(snapshot(9))
  assert.equal(store.snapshot?.rev, 100)
})

test('a lower rev noted while an ordinary refresh runs gets its own forced refresh after it', async () => {
  const { orca, store, after } = await holding()
  void store.refresh()
  store.noteRev(3, after)
  assert.equal(orca.calls.length, 1)
  await orca.answer(snapshot(100))
  assert.equal(orca.calls.length, 2)
  await orca.answer(snapshot(3))
  assert.equal(store.snapshot?.rev, 3)
})

test('a forced refresh that fails is retried, still forced', async () => {
  const { clock, orca, store, after } = await holding()
  store.noteRev(3, after)
  await orca.refuse()
  assert.equal(store.lost, true)
  store.noteRev(3, clock.now())
  await clock.advance(1000)
  await orca.answer(snapshot(3))
  assert.equal(store.snapshot?.rev, 3)
  assert.equal(store.lost, false)
})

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
