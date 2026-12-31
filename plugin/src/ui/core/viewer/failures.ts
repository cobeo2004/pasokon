// How many times in a row there was no picture to be had. The second stays.

import type { Viewer } from './viewer.ts'

const LASTED_MS = 10_000

export function createFailures(now: () => number) {
  let failures = 0

  return {
    /** Counts one. True from the second in a row: that one stays. */
    count: (): boolean => ++failures >= 2,
    /** What was counted is forgotten. */
    forget(): void {
      failures = 0
    },
    /** A picture was drawn. Only one that lasted starts the count again, or one that dies at once reopens for ever. */
    drawn(viewer: Viewer): void {
      viewer.liveAt ??= now()
      if (now() - viewer.liveAt >= LASTED_MS) failures = 0
    }
  }
}
