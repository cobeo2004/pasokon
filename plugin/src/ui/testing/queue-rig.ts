import type { Failure, InputEvent, Result } from '../../protocol.ts'
import { createInputQueue } from '../core/input/input-queue.ts'
import { done } from '../core/result.ts'
import { fakeClock, settle } from './fake-clock.ts'
import { fakeSpace } from './fake-space.ts'
import { key } from './input.ts'

export const rateLimited = (retryAfterMs: number) => Object.assign(new Error('slow down'), { code: 'rate_limited', retryAfterMs })

/** A queue whose sends a test answers by hand. */
export function rig() {
  const clock = fakeClock(1000)
  const sent: InputEvent[][] = []
  const reports: Failure[] = []
  const waiting: { resolve: (result: Result) => void; reject: (error: Error) => void }[] = []
  const queue = createInputQueue({
    send: (events) => {
      sent.push(events)
      return new Promise<Result>((resolve, reject) => waiting.push({ resolve, reject }))
    },
    now: clock.now,
    setTimer: clock.setTimer,
    onError: (failure) => reports.push(failure)
  })
  return {
    clock,
    sent,
    reports,
    queue,
    push: (...events: InputEvent[]) => events.forEach(queue.push),
    async answer(result: Result = done(null)) {
      waiting.shift()!.resolve(result)
      await settle()
    },
    async refuse(error: Error) {
      waiting.shift()!.reject(error)
      await settle()
    },
    /** Sends a first key so that whatever follows gathers behind a call in flight. */
    async occupy() {
      queue.push(key('F1', true))
      queue.push(key('F1', false))
      await settle()
    }
  }
}

/** A queue sending to a Space behind a link whose answers take `latency` ms. */
export function linked(latency: number) {
  const clock = fakeClock(1000)
  const space = fakeSpace(clock, { latency })
  const reports: Failure[] = []
  const queue = createInputQueue({
    send: space.send,
    now: clock.now,
    setTimer: clock.setTimer,
    onError: (failure) => reports.push(failure)
  })
  return { clock, space, reports, queue, push: (...events: InputEvent[]) => events.forEach(queue.push) }
}

export const kinds = (events: InputEvent[]) => events.map((e) => (e.kind === 'key' ? `${e.code}${e.down ? '+' : '-'}` : e.kind))
