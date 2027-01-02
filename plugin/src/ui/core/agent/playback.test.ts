import { assert, test } from 'orca/testing'
import type { AgentAction, AgentActionKind } from '../../../protocol.ts'
import { fakeClock } from '../../testing/fake-clock.ts'
import type { Step } from './agent-model.ts'
import { createPlayback } from './playback.ts'

/** A click at `at`, told apart by its place: `n` hundredths across. */
const action = (n: number, at: number, kind: AgentActionKind = 'click'): AgentAction => ({ seq: n, at, kind, x: n / 100, y: 0.5 })

function setUp() {
  const clock = fakeClock()
  /** When each step was shown, which it was and how many rings it had. */
  const shown: [number, number, number][] = []
  const steps: Step[] = []
  let cleared = 0
  const playback = createPlayback({
    setTimer: clock.setTimer,
    show(step) {
      shown.push([clock.now(), Math.round(step.point!.x * 100), step.rings])
      steps.push(step)
    },
    clear: () => void cleared++
  })
  return { clock, playback, shown, steps, cleared: () => cleared, times: () => shown.map(([time]) => time) }
}

test('one action is shown at once, with its ring', () => {
  const { playback, shown, clock } = setUp()
  playback.play([action(1, 5000)])
  assert.deepEqual(shown, [[0, 1, 1]])
  assert.equal(clock.pending(), 0)
})

test('the rest are spaced by their `at`', async () => {
  const { playback, shown, clock } = setUp()
  playback.play([action(1, 5000), action(2, 5100), action(3, 5250)])
  assert.deepEqual(shown, [[0, 1, 1]])
  await clock.advance(1000)
  assert.deepEqual(shown, [[0, 1, 1], [100, 2, 1], [250, 3, 1]])
})

test('sixteen actions over seconds are squeezed into 400 ms, in proportion', async () => {
  const { playback, times, clock } = setUp()
  playback.play(Array.from({ length: 16 }, (_, i) => action(i + 1, 5000 + i * 1000)))
  await clock.advance(399)
  assert.equal(times().length, 15)
  await clock.advance(1)
  assert.equal(times().length, 16)
  assert.equal(Math.round(times()[5]!), Math.round((400 * 5) / 15))
})

test('an `at` that goes back, or is no number, counts as no gap', async () => {
  const { playback, times, clock } = setUp()
  playback.play([action(1, 5000), action(2, 4000), action(3, 4100), action(4, NaN), action(5, 4200)])
  await clock.advance(1000)
  assert.deepEqual(times(), [0, 0, 100, 100, 100])
})

test('a kind that is not known takes no time and shows nothing', async () => {
  const { playback, shown, clock } = setUp()
  playback.play([action(1, 5000), action(2, 5100, 'pinch' as AgentActionKind), action(3, 5200)])
  await clock.advance(1000)
  assert.deepEqual(shown, [[0, 1, 1], [200, 3, 1]])
})

test('a new post skips to the end of the one playing: its last action, without its ring', async () => {
  const { playback, shown, clock } = setUp()
  playback.play([action(1, 0), action(2, 100), action(3, 200, 'double_click')])
  await clock.advance(50)
  playback.play([action(4, 300), action(5, 400)])
  assert.deepEqual(shown, [[0, 1, 1], [50, 3, 0], [50, 4, 1]])
  await clock.advance(1000)
  assert.deepEqual(shown.at(-1), [150, 5, 1])
  assert.equal(shown.length, 4, 'nothing more of the first post')
})

test('a drag skipped to goes straight to its end, with its word and no line', () => {
  const { playback, steps } = setUp()
  playback.play([action(1, 0), { ...action(2, 100, 'drag'), toX: 0.5, toY: 0.75 }])
  playback.play([action(3, 200)])
  assert.deepEqual(steps[1], { point: { x: 0.5, y: 0.75 }, line: null, rings: 0, word: 'drag' })
  assert.equal(steps.length, 3, 'and the new post plays after it')
})

test('a post that has been played out is not skipped to again', async () => {
  const { playback, shown, clock } = setUp()
  playback.play([action(1, 0), action(2, 100)])
  await clock.advance(100)
  playback.play([action(3, 200)])
  assert.deepEqual(shown.map(([, n]) => n), [1, 2, 3])
})

test('an empty list clears, and nothing more is shown', async () => {
  const { playback, shown, cleared, clock } = setUp()
  playback.play([action(1, 0), action(2, 100)])
  playback.play([])
  assert.equal(cleared(), 1)
  await clock.advance(1000)
  assert.deepEqual(shown.map(([, n]) => n), [1])
  assert.equal(clock.pending(), 0)
})

test('stop leaves nothing to run', () => {
  const { playback, clock, cleared } = setUp()
  playback.play([action(1, 0), action(2, 100)])
  playback.stop()
  assert.equal(clock.pending(), 0)
  assert.equal(cleared(), 0)
})
