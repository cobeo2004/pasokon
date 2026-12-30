// A Space for tests: it holds what reaches it, behind a link that answers late and can drop.

import type { InputEvent, Result } from '../../protocol.ts'
import { done, fail } from '../core/result.ts'

/** `KeyA+`, `left-`, `move`. */
export const short = (event: InputEvent): string =>
  event.kind === 'key'
    ? `${event.code}${event.down ? '+' : '-'}`
    : event.kind === 'button'
      ? `${event.button}${event.down ? '+' : '-'}`
      : event.kind

export function fakeSpace(
  clock: { now: () => number; setTimer: (run: () => void, ms: number) => () => void },
  {
    latency = 0,
    arrives = () => false,
    onArrive = () => {}
  }: {
    /** How long an answer takes. */
    latency?: number
    /** Whether a send that is going to fail still gets there. */
    arrives?: () => boolean
    onArrive?: (event: InputEvent) => void
  } = {}
) {
  /** Keys by code and buttons by name. */
  const down = new Set<string>()
  const arrived: string[] = []
  let droppedUntil = 0
  return {
    down,
    /** Every event that got there, in order. */
    arrived,
    /** Sends fail for at least this long from now. */
    drop(ms: number): void {
      droppedUntil = Math.max(droppedUntil, clock.now() + ms)
    },
    send(events: InputEvent[]): Promise<Result> {
      const dropped = clock.now() < droppedUntil
      if (!dropped || arrives()) {
        for (const event of events) {
          arrived.push(short(event))
          if (event.kind === 'key' || event.kind === 'button') {
            const id = event.kind === 'key' ? event.code : event.button
            if (event.down) down.add(id)
            else down.delete(id)
          }
          onArrive(event)
        }
      }
      const answer = dropped ? fail('backend_failed', 'The link dropped.') : done(null)
      return new Promise((resolve) => clock.setTimer(() => resolve(answer), latency))
    }
  }
}
