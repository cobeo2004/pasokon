import { afterEach, assert, beforeEach, test } from 'orca/testing'
import type { Surface } from '../../view/surface.ts'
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
