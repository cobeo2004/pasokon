// How many times in a row there was no picture to be had. The second stays.

import type { Viewer } from './viewer.ts'

const LASTED_MS = 10_000
/** This long of frames with no picture read from any of them is no picture to be had. */
const UNREAD_MS = 10_000

export function createFailures(now: () => number) {
  let failures = 0

  return {
    /** Counts one. True from the second in a row: that one stays. */
    count: (): boolean => ++failures >= 2,
    /** What was counted is forgotten. */
    forget(): void {
      failures = 0
    },
    /** A picture was read. Only one that lasted starts the count again, or one that dies at once reopens for ever. */
    decoded(viewer: Viewer): void {
      viewer.liveAt ??= now()
      if (now() - viewer.liveAt >= LASTED_MS) failures = 0
    },
    /** The page shows again: while hidden it may have got no frames, so their 10 s start over. */
    restart(viewer: Viewer): void {
      viewer.framesAt = null
    },
    /** A frame came. True once they have come for 10 s without one picture read. */
    unread(viewer: Viewer): boolean {
      viewer.framesAt ??= now()
      return viewer.liveAt === null && now() - viewer.framesAt >= UNREAD_MS
    }
  }
}
