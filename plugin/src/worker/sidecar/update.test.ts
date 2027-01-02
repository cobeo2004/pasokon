import { assert, test } from 'orca/testing'
import { fakeClock } from '../../ui/testing/fake-clock.ts'
import { createUpdateWatcher, UPDATE_CHECK_MS } from './update.ts'

test('asks every 30 s through the clock and reports only changes', async () => {
  const clock = fakeClock(1000)
  let ready = false
  const seen: boolean[] = []
  const watcher = createUpdateWatcher({
    clock,
    updated: () => ready,
    onChange: (value) => seen.push(value)
  })
  watcher.start()
  await clock.advance(UPDATE_CHECK_MS - 1)
  assert.deepEqual(seen, [])
  ready = true
  await clock.advance(1)
  assert.deepEqual(seen, [true])
  await clock.advance(UPDATE_CHECK_MS)
  assert.deepEqual(seen, [true], 'unchanged answer is not reported again')
  ready = false
  await clock.advance(UPDATE_CHECK_MS)
  assert.deepEqual(seen, [true, false])
  watcher.stop()
  assert.equal(clock.pending(), 0)
  ready = true
  await clock.advance(UPDATE_CHECK_MS)
  assert.deepEqual(seen, [true, false])
})

test('check asks at once without adding another timer', async () => {
  const clock = fakeClock(1000)
  let ready = false
  const seen: boolean[] = []
  const watcher = createUpdateWatcher({
    clock,
    updated: () => ready,
    onChange: (value) => seen.push(value)
  })
  watcher.start()
  assert.equal(clock.pending(), 1)
  ready = true
  watcher.check()
  assert.deepEqual(seen, [true])
  assert.equal(clock.pending(), 1)
  ready = false
  watcher.check()
  assert.deepEqual(seen, [true, false])
  watcher.stop()
  assert.equal(clock.pending(), 0)
})
