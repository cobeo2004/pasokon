// Random sessions with a fixed list of seeds: presses, releases, moves and blur over a link that is
// slow, drops, throws and limits the rate. The tests beside this one fix the cases already found;
// this one looks for timings.

import { assert, test } from 'orca/testing'
import type { InputEvent } from '../../../protocol.ts'
import { fakeClock } from '../../testing/fake-clock.ts'
import { fakeSpace } from '../../testing/fake-space.ts'
import { key, move, press } from '../../testing/input.ts'
import { createInputQueue } from './input-queue.ts'

const SEEDS = Array.from({ length: 60 }, (_, i) => i + 1)
const LATENCIES = [0, 40, 150]
const THINGS = ['ShiftLeft', 'ControlLeft', 'KeyW', 'left']

/** A small seeded generator (mulberry32): a failure can be run again from its seed. */
function random(seed: number) {
  let state = seed
  return (below: number): number => {
    state = (state + 0x6d2b79f5) | 0
    let t = Math.imul(state ^ (state >>> 15), 1 | state)
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t
    return ((t ^ (t >>> 14)) >>> 0) % below
  }
}

const change = (name: string, down: boolean) => (name === 'left' ? press(down) : key(name, down))

/** What went wrong in one session, or null. */
async function session(seed: number, latency: number): Promise<string | null> {
  const chance = random(seed * 1000 + latency)
  const clock = fakeClock(1000)
  /** What the person holds: their press, its place in the order of things and whether it got there. */
  const fingers = new Map<string, { press: InputEvent; at: number; there: boolean }>()
  /** Counts presses and failures: several can share a millisecond. */
  let order = 0
  let failedAt = 0
  let underFinger: string | null = null
  /** What the person has let go and not pressed again, and what that was as they made each press. */
  const lifted = new Set<string>()
  const liftedAt = new Map<InputEvent, string[]>()
  let pressedOverOld: string | null = null
  let limitedUntil = 0
  const space = fakeSpace(clock, {
    latency,
    arrives: () => chance(2) === 0,
    onArrive(event) {
      if (event.kind !== 'key' && event.kind !== 'button') return
      const id = event.kind === 'key' ? event.code : event.button
      const old = liftedAt.get(event)?.find((other) => other !== id && space.down.has(other))
      if (old) pressedOverOld ??= `${id} was pressed while ${old}, let go before, was still down`
      const held = fingers.get(id)
      if (!held) return
      if (event === held.press) held.there = true
      // An up that is not theirs is one of the queue's own: right only after a send has failed.
      else if (!event.down && held.there && failedAt < held.at) underFinger ??= id
    }
  })
  const queue = createInputQueue({
    async send(events) {
      // A refused send reaches nothing.
      if (clock.now() < limitedUntil) throw Object.assign(new Error(), { code: 'rate_limited', retryAfterMs: chance(1500) })
      const result = await space.send(events)
      if (!result.ok) {
        failedAt = ++order
        if (chance(2) === 0) throw Object.assign(new Error(), { code: 'timeout' })
      }
      return result
    },
    now: clock.now,
    setTimer: clock.setTimer,
    onError: () => {}
  })
  const lift = (name: string) => {
    fingers.delete(name)
    lifted.add(name)
    queue.push(change(name, false))
  }
  /** The window loses focus: everything held is let go at once. */
  const blur = () => {
    for (const name of fingers.keys()) lifted.add(name)
    fingers.clear()
    queue.releaseAll()
  }
  /** Once the link is back and the mouse has moved, the Space may hold nothing the person does not. */
  async function quiet(): Promise<string | null> {
    await clock.advance(20_000)
    queue.push(move(0.5))
    await clock.advance(5000)
    const stuck = [...space.down].filter((id) => !fingers.has(id))
    return stuck.length ? `left down: ${stuck.join(', ')}` : null
  }

  for (let step = 1; step <= 60; step++) {
    // Now and then the link drops, sometimes for longer than every try together.
    if (chance(10) === 0) space.drop(chance(6) === 0 ? 7000 : 50 + chance(1500))
    if (chance(12) === 0) limitedUntil = clock.now() + 50 + chance(2500)
    if (chance(15) === 0) blur()
    const name = THINGS[chance(THINGS.length)]!
    if (chance(5) === 0) queue.push(move(chance(100) / 100))
    else if (fingers.has(name)) lift(name)
    else {
      const event = change(name, true)
      fingers.set(name, { press: event, at: ++order, there: false })
      liftedAt.set(event, [...lifted])
      lifted.delete(name)
      queue.push(event)
    }
    await clock.advance(chance(250))
    // A key stuck now would be hidden by the next press of it, so look along the way.
    if (step % 6 === 0) {
      const stuck = await quiet()
      if (stuck) return pressedOverOld ?? stuck
    }
  }
  for (const name of [...fingers.keys()]) {
    lift(name)
    await clock.advance(chance(100))
  }
  const stuck = await quiet()
  return underFinger ? `${underFinger} was released under the finger` : (pressedOverOld ?? stuck)
}

test('random sessions leave nothing down, release nothing held without a failure, and keep the order', async () => {
  const failures: string[] = []
  for (const latency of LATENCIES) {
    for (const seed of SEEDS) {
      const wrong = await session(seed, latency)
      if (wrong) failures.push(`seed ${seed}, ${latency} ms: ${wrong}`)
    }
  }
  assert.deepEqual(failures.slice(0, 8), [], `${failures.length} of ${SEEDS.length * LATENCIES.length} sessions failed`)
})
