// Checks whether a newer pasokon program is installed, on a timer and on demand.

import type { Clock } from '../deps.ts'

export const UPDATE_CHECK_MS = 30_000

export type UpdateWatcher = {
  start(): void
  check(): void
  /** A new service run: health forgot the row, so ask as if for the first time. */
  ready(): void
  stop(): void
}

export function createUpdateWatcher({
  clock,
  updated,
  onChange
}: {
  clock: Clock
  updated: () => boolean
  onChange: (ready: boolean) => void
}): UpdateWatcher {
  let started = false
  let stopped = false
  let last = false
  let timer: (() => void) | null = null

  const ask = (): void => {
    if (stopped) return
    const next = updated()
    if (next === last) return
    last = next
    onChange(next)
  }

  const schedule = (): void => {
    if (stopped) return
    timer = clock.setTimer(() => {
      timer = null
      ask()
      schedule()
    }, UPDATE_CHECK_MS)
  }

  return {
    start() {
      if (started || stopped) return
      started = true
      schedule()
    },
    check() {
      if (!stopped) ask()
    },
    ready() {
      last = false
      ask()
    },
    stop() {
      stopped = true
      timer?.()
      timer = null
    }
  }
}
