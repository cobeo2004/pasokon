import { afterEach, assert, beforeEach, test } from 'orca/testing'
import type { Surface } from '../../view/surface/surface.ts'
import { useFakeDocument } from '../../testing/fake-dom.ts'
import { fakeSurface } from '../../testing/fake-surface.ts'
import { snapshot, space } from '../../testing/snapshots.ts'
import { createShowWish } from './show-wish.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

function setUp(spaces = [space('app')]) {
  const host = fakeSurface(fake.document, snapshot(1, { spaces }))
  const shown: string[] = []
  const surface = Object.assign(host.surface as object, { show: (id: string) => void shown.push(id) }) as unknown as Surface
  const wish = createShowWish(surface, { say: () => {} })
  return {
    ...host,
    shown,
    wish,
    arrive(...ids: string[]) {
      host.store.snapshot = snapshot(2, { spaces: ids.map((id) => space(id)) })
      wish.check()
    }
  }
}

test('a new computer is shown as soon as a Snapshot holds it, and only once', () => {
  const { wish, shown, arrive } = setUp()
  wish.want('new')
  assert.deepEqual(shown, [])
  arrive('app')
  assert.deepEqual(shown, [])
  arrive('app', 'new')
  arrive('app', 'new')
  assert.deepEqual(shown, ['new'])
})

test('one the Snapshot holds already is shown at once', () => {
  const { wish, shown } = setUp([space('app'), space('new')])
  wish.want('new')
  assert.deepEqual(shown, ['new'])
})

test('the wish lapses after 10 s', async () => {
  const early = setUp()
  early.wish.want('new')
  await early.clock.advance(9999)
  early.arrive('new')
  assert.deepEqual(early.shown, ['new'])
  const late = setUp()
  late.wish.want('new')
  await late.clock.advance(10_000)
  late.arrive('new')
  assert.deepEqual(late.shown, [])
})

test('it is dropped when the person shows another, and a newer wish replaces it', async () => {
  const dropped = setUp()
  dropped.wish.want('new')
  dropped.wish.drop()
  dropped.arrive('new')
  assert.deepEqual(dropped.shown, [])
  const { wish, shown, arrive, clock } = setUp()
  wish.want('old')
  await clock.advance(6000)
  wish.want('new')
  await clock.advance(6000) // the first wish's time has passed, not the second's
  arrive('old', 'new')
  assert.deepEqual(shown, ['new'])
})

test('what was asked for is shown only if nothing was picked while the answer was awaited', () => {
  const plain = setUp()
  plain.wish.ask()('new')
  plain.arrive('new')
  assert.deepEqual(plain.shown, ['new'])
  const picked = setUp()
  const came = picked.wish.ask()
  picked.wish.drop()
  came('new')
  picked.arrive('new')
  assert.deepEqual(picked.shown, [])
  // What is asked for after the pick is shown again.
  picked.wish.ask()('new')
  assert.deepEqual(picked.shown, ['new'])
})

test('of two asked for, the newer wins: the older answer is ignored when it comes second', () => {
  const r = setUp()
  const older = r.wish.ask()
  const newer = r.wish.ask()
  newer('two')
  older('one')
  r.arrive('one', 'two')
  assert.deepEqual(r.shown, ['two'])
  older('one') // nor once the newer one is on show
  assert.deepEqual(r.shown, ['two'])
})

test('an older answer that comes first is shown, and replaced when the newer one comes', () => {
  const r = setUp()
  const older = r.wish.ask()
  const newer = r.wish.ask()
  older('one')
  r.arrive('one')
  newer('two')
  r.arrive('one', 'two')
  assert.deepEqual(r.shown, ['one', 'two'])
})

test('a newer ask that is refused, and so never answered with a computer, changes nothing', () => {
  const r = setUp()
  const older = r.wish.ask()
  r.wish.ask()
  older('one')
  r.arrive('one')
  assert.deepEqual(r.shown, ['one'])
})
