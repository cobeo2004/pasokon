// The 3 s after pasokon stops being ready, in which the page stays as it is.

import { assert, test } from 'orca/testing'
import { fakeClock } from '../../testing/fake-clock.ts'
import { createSettling, SETTLING_MS } from './settling.ts'

function rig() {
  const clock = fakeClock()
  let changes = 0
  const settling = createSettling({ setTimer: clock.setTimer, changed: () => changes++ })
  return { clock, settling, changes: () => changes }
}

test('a page lasts 3 s unready before it gives way', () => assert.equal(SETTLING_MS, 3_000))

test('back within 3 s: it ends then, and nothing is drawn for it later', async () => {
  const { clock, settling, changes } = rig()
  settling.seen('ok')
  assert.equal(settling.on, false)
  settling.seen('blocked')
  assert.equal(settling.on, true)
  await clock.advance(2_500)
  assert.equal(settling.on, true)
  settling.seen('ok')
  assert.equal(settling.on, false)
  await clock.advance(10_000)
  assert.equal(changes(), 0)
  assert.equal(clock.pending(), 0)
})

test('not back: it ends at 3 s, draws once, and does not start over while still unready', async () => {
  const { clock, settling, changes } = rig()
  settling.seen('ok')
  settling.seen('blocked')
  await clock.advance(2_999)
  assert.equal(settling.on, true)
  assert.equal(changes(), 0)
  await clock.advance(1)
  assert.equal(settling.on, false)
  assert.equal(changes(), 1)
  settling.seen('blocked')
  settling.seen('checking')
  assert.equal(settling.on, false)
  await clock.advance(10_000)
  assert.equal(changes(), 1)
})

test('blocked, checking and blocked again count 3 s from the first', async () => {
  const { clock, settling, changes } = rig()
  settling.seen('ok')
  settling.seen('blocked')
  await clock.advance(1_000)
  settling.seen('checking')
  await clock.advance(1_000)
  settling.seen('blocked')
  assert.equal(settling.on, true)
  await clock.advance(1_000)
  assert.equal(settling.on, false)
  assert.equal(changes(), 1)
})

test('never ready on this page: there is nothing to hold on to', async () => {
  const { clock, settling, changes } = rig()
  for (const health of ['checking', 'blocked', 'checking'] as const) {
    settling.seen(health)
    assert.equal(settling.on, false)
  }
  await clock.advance(10_000)
  assert.equal(changes(), 0)
})

test('twice in a row: each gets its own 3 s', async () => {
  const { clock, settling, changes } = rig()
  settling.seen('ok')
  settling.seen('blocked')
  await clock.advance(1_000)
  settling.seen('ok')
  settling.seen('checking')
  await clock.advance(2_999)
  assert.equal(settling.on, true)
  await clock.advance(1)
  assert.equal(settling.on, false)
  assert.equal(changes(), 1)
})

test('stopping ends the timer', async () => {
  const { clock, settling, changes } = rig()
  settling.seen('ok')
  settling.seen('blocked')
  settling.stop()
  assert.equal(settling.on, false)
  assert.equal(clock.pending(), 0)
  await clock.advance(10_000)
  assert.equal(changes(), 0)
})
