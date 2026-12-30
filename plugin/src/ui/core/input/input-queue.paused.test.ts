// What is said of a batch that had left when the queue was paused, going by what became of it.

import { assert, test } from 'orca/testing'
import type { Failure, InputEvent, Result } from '../../../protocol.ts'
import { fakeClock, settle } from '../../testing/fake-clock.ts'
import { key, move, press, scroll } from '../../testing/input.ts'
import { done, fail } from '../result.ts'
import { createInputQueue } from './input-queue.ts'

const tooFast = Object.assign(new Error('slow down'), { code: 'rate_limited', retryAfterMs: 500 })

/** A queue with one batch of `events` on its way, which a test answers. */
async function onItsWay(...events: InputEvent[]) {
  const clock = fakeClock(1000)
  const sent: InputEvent[][] = []
  const reports: [Failure['code'], boolean][] = []
  const waiting: { resolve: (result: Result) => void; reject: (error: Error) => void }[] = []
  const queue = createInputQueue({
    send: (batch) => {
      sent.push(batch)
      return new Promise<Result>((resolve, reject) => waiting.push({ resolve, reject }))
    },
    now: clock.now,
    setTimer: clock.setTimer,
    onError: (failure, movesOnly) => reports.push([failure.code, movesOnly])
  })
  for (const event of events) queue.push(event)
  await settle()
  assert.equal(sent.length, 1)
  return {
    queue,
    sent,
    reports,
    async answer(result: Result | Error) {
      if (result instanceof Error) waiting.shift()!.reject(result)
      else waiting.shift()!.resolve(result)
      await settle()
      await clock.advance(5000)
    }
  }
}

const down = key('KeyA', true)

test('a press or a scroll that then fails, or is refused as too fast, is said to be lost, once', async () => {
  for (const event of [down, press(true), scroll(40)]) {
    for (const answer of [fail<null>('backend_failed', 'The link dropped.'), new Error('timeout'), tooFast]) {
      const it = await onItsWay(event)
      it.queue.pause()
      await it.answer(answer)
      assert.deepEqual(it.reports, [['backend_failed', false]], `${event.kind}`)
      assert.equal(it.sent.length, 1, 'and it is not sent again')
    }
  }
})

test('nothing is said of one that got there, or whose lease or viewer has gone', async () => {
  for (const answer of [done(null), fail<null>('stale_lease', 'The lease moved on.'), fail<null>('viewer_gone', 'The viewer closed.')]) {
    const it = await onItsWay(down)
    it.queue.pause()
    await it.answer(answer)
    assert.deepEqual(it.reports, [])
  }
})

test('nothing is said of movement alone, or of a release alone', async () => {
  for (const event of [move(0.2), key('KeyA', false), press(false)]) {
    for (const answer of [fail<null>('backend_failed', 'The link dropped.'), tooFast]) {
      const it = await onItsWay(event)
      it.queue.pause()
      await it.answer(answer)
      assert.deepEqual(it.reports, [], event.kind)
    }
  }
})

test('nothing is said of what `clear` dropped, whether or not a pause came first', async () => {
  for (const paused of [false, true]) {
    for (const answer of [fail<null>('backend_failed', 'The link dropped.'), tooFast]) {
      const it = await onItsWay(down)
      if (paused) it.queue.pause()
      it.queue.clear()
      await it.answer(answer)
      assert.deepEqual(it.reports, [])
    }
  }
})
