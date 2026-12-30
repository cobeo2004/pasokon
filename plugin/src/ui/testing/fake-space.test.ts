import { assert, test } from 'orca/testing'
import { fakeClock } from './fake-clock.ts'
import { fakeSpace } from './fake-space.ts'
import { move } from './input.ts'

test('a short drop during a long one does not end the long one early', async () => {
  const clock = fakeClock(1000)
  const space = fakeSpace(clock)
  space.drop(7000)
  space.drop(50)
  await clock.advance(1000)
  const sent = space.send([move(0.5)])
  await clock.advance(0)
  assert.equal((await sent).ok, false)
})
