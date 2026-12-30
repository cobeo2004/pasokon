import { assert, test } from 'orca/testing'
import { fakeClock } from '../../testing/fake-clock.ts'
import { frame } from '../../testing/frames.ts'
import { createFrameGate } from './frame-gate.ts'

const drawn = { draw: true, needKey: false }
const ignored = { draw: false, needKey: false }
const asks = { draw: false, needKey: true }

function gate() {
  const clock = fakeClock(10_000)
  return { clock, gate: createFrameGate({ viewerId: 'v1', now: clock.now }) }
}

test('a key frame starts the picture and the deltas after it follow', () => {
  const { gate: g } = gate()
  assert.deepEqual(g.accept(frame(1, { key: true })), drawn)
  assert.deepEqual(g.accept(frame(2)), drawn)
  assert.deepEqual(g.accept(frame(3)), drawn)
})

test('a first frame that is not a key frame asks for one', () => {
  const { gate: g } = gate()
  assert.deepEqual(g.accept(frame(5)), asks)
})

test('frames of another viewer are ignored and change nothing', () => {
  const { gate: g } = gate()
  g.accept(frame(1, { key: true }))
  assert.deepEqual(g.accept(frame(9, { viewerId: 'old' })), ignored)
  assert.deepEqual(g.accept(frame(2)), drawn)
})

test('after a sequence gap nothing draws until a key frame', () => {
  const { gate: g } = gate()
  g.accept(frame(1, { key: true }))
  assert.deepEqual(g.accept(frame(3)), asks)
  assert.deepEqual(g.accept(frame(4)), ignored)
  assert.deepEqual(g.accept(frame(5, { key: true })), drawn)
  assert.deepEqual(g.accept(frame(6)), drawn)
})

test('a key frame that itself follows a gap draws straight away', () => {
  const { gate: g } = gate()
  g.accept(frame(1, { key: true }))
  assert.deepEqual(g.accept(frame(4, { key: true })), drawn)
})

test('a new epoch waits for its key frame, and older epochs are ignored', () => {
  const { gate: g } = gate()
  g.accept(frame(1, { key: true }))
  assert.deepEqual(g.accept(frame(2, { epoch: 2 })), asks)
  assert.deepEqual(g.accept(frame(3, { epoch: 1 })), ignored)
  assert.deepEqual(g.accept(frame(4, { epoch: 2, key: true })), drawn)
  assert.deepEqual(g.accept(frame(5, { epoch: 2 })), drawn)
})

test('a repeated or late delta is ignored without losing the picture', () => {
  const { gate: g } = gate()
  g.accept(frame(1, { key: true }))
  g.accept(frame(2))
  assert.deepEqual(g.accept(frame(2)), ignored)
  assert.deepEqual(g.accept(frame(1)), ignored)
  assert.deepEqual(g.accept(frame(3)), drawn)
})

test('a key is asked for at most once a second', async () => {
  const { gate: g, clock } = gate()
  g.accept(frame(1, { key: true }))
  assert.deepEqual(g.accept(frame(3)), asks)
  await clock.advance(999)
  assert.deepEqual(g.accept(frame(4)), ignored)
  await clock.advance(1)
  assert.deepEqual(g.accept(frame(5)), asks)
})

test('a lost decoder makes the gate wait for a key frame and asks once a second', async () => {
  const { gate: g, clock } = gate()
  g.accept(frame(1, { key: true }))
  assert.equal(g.requestKey(), true)
  assert.equal(g.requestKey(), false)
  assert.deepEqual(g.accept(frame(2)), ignored)
  await clock.advance(1000)
  assert.deepEqual(g.accept(frame(3)), asks)
  assert.deepEqual(g.accept(frame(4, { key: true })), drawn)
})

test('jpeg draws across gaps and never asks for a key', () => {
  const { gate: g } = gate()
  const jpeg = { codec: 'jpeg', key: true } as const
  assert.deepEqual(g.accept(frame(1, jpeg)), drawn)
  assert.deepEqual(g.accept(frame(7, jpeg)), drawn)
  assert.deepEqual(g.accept(frame(8, { ...jpeg, epoch: 2 })), drawn)
})

test('a jpeg older than the last one drawn is dropped', () => {
  const { gate: g } = gate()
  const jpeg = { codec: 'jpeg', key: true } as const
  g.accept(frame(7, jpeg))
  assert.deepEqual(g.accept(frame(6, jpeg)), ignored)
  assert.deepEqual(g.accept(frame(8, jpeg)), drawn)
})

test('after jpeg, h264 starts again from a key frame', () => {
  const { gate: g } = gate()
  g.accept(frame(1, { key: true }))
  g.accept(frame(2, { codec: 'jpeg', key: true }))
  assert.deepEqual(g.accept(frame(3)), asks)
})
