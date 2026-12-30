// Which frames may be drawn. An H.264 delta depends on the ones before it, so after a gap, a new
// epoch or a lost decoder nothing is drawn until a key frame. JPEG frames stand alone.

import type { Frame } from '../../../protocol.ts'

const KEY_REQUEST_GAP_MS = 1000

export function createFrameGate({ viewerId, now }: { viewerId: string; now: () => number }) {
  let epoch = -1
  let lastSeq = -1
  let waitingForKey = true
  let askedAt = -Infinity

  /** True when a key may be asked for now; at most once a second. */
  function ask(): boolean {
    if (now() - askedAt < KEY_REQUEST_GAP_MS) return false
    askedAt = now()
    return true
  }

  return {
    accept(frame: Frame): { draw: boolean; needKey: boolean } {
      const skip = { draw: false, needKey: false }
      if (frame.viewerId !== viewerId || frame.epoch < epoch) return skip
      const newEpoch = frame.epoch > epoch

      if (frame.codec === 'jpeg') {
        if (!newEpoch && frame.seq < lastSeq) return skip
        epoch = frame.epoch
        lastSeq = frame.seq
        waitingForKey = true // an H.264 delta cannot build on a still picture
        return { draw: true, needKey: false }
      }

      if (!newEpoch && frame.seq <= lastSeq) return skip
      if (newEpoch || frame.seq !== lastSeq + 1) waitingForKey = true
      epoch = frame.epoch
      lastSeq = frame.seq
      if (frame.key) waitingForKey = false
      return waitingForKey ? { draw: false, needKey: ask() } : { draw: true, needKey: false }
    },

    /** The decoder lost its place: wait for a key frame. True when a request should go out now. */
    requestKey(): boolean {
      waitingForKey = true
      return ask()
    }
  }
}
