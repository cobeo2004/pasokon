import { assert, test } from 'orca/testing'
import { fakeClock } from '../testing/fake-clock.ts'
import { PACING, TokenBucket } from './pacing.ts'

function drain(bucket: TokenBucket): number {
  let taken = 0
  while (bucket.take()) taken++
  return taken
}

test('the constants are the agreed ones', () => {
  assert.deepEqual(PACING, { capacity: 20, refillPerSecond: 8, movesOnlyTokens: 10, movesOnlyGapMs: 125 })
})

test('a new bucket holds 20 and then refuses', () => {
  const clock = fakeClock()
  const bucket = new TokenBucket(clock.now)
  assert.equal(drain(bucket), 20)
  assert.equal(bucket.take(), false)
})

test('it refills 8 a second', async () => {
  const clock = fakeClock()
  const bucket = new TokenBucket(clock.now)
  drain(bucket)
  await clock.advance(124)
  assert.equal(bucket.take(), false)
  await clock.advance(1)
  assert.equal(bucket.take(), true)
  await clock.advance(1000)
  assert.equal(drain(bucket), 8)
})

test('a long rest never holds more than 20', async () => {
  const clock = fakeClock()
  const bucket = new TokenBucket(clock.now)
  drain(bucket)
  await clock.advance(60_000)
  assert.equal(drain(bucket), 20)
})

test('it says how long until a number of tokens is there', async () => {
  const clock = fakeClock()
  const bucket = new TokenBucket(clock.now)
  assert.equal(bucket.msUntil(10), 0)
  drain(bucket)
  assert.equal(bucket.msUntil(1), 125)
  assert.equal(bucket.msUntil(10), 1250)
  await clock.advance(1000)
  assert.equal(bucket.msUntil(10), 250)
})

test('a greedy sender never passes 100 sends in any 10 seconds', async () => {
  const clock = fakeClock()
  const bucket = new TokenBucket(clock.now)
  const sends: number[] = []
  for (let ms = 0; ms < 60_000; ms += 5) {
    while (bucket.take()) sends.push(clock.now())
    await clock.advance(5)
  }
  let start = 0
  let worst = 0
  for (let i = 0; i < sends.length; i++) {
    while (sends[i]! - sends[start]! >= 10_000) start++
    worst = Math.max(worst, i - start + 1)
  }
  assert.ok(worst <= 100, `${worst} sends in one window`)
  assert.ok(worst >= 99, 'the test reaches the cap')
})
