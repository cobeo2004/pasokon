// The watch on a picture that has gone quiet: it asks for a key frame, then gives up.

import type { Viewer } from './viewer.ts'

const ASK_KEY_MS = 5_000
const SILENT_MS = 10_000

export function createSilenceWatch({
  now,
  setTimer,
  current,
  hidden,
  askKey,
  onSilent
}: {
  now: () => number
  setTimer: (run: () => void, ms: number) => () => void
  /** The viewer now held. */
  current: () => Viewer | null
  hidden: () => boolean
  askKey: () => void
  onSilent: () => void
}) {
  let cancelWatch: (() => void) | undefined

  /** Runs when the silence reaches its next mark. Drawn frames only move `heardAt`. */
  function watch(): void {
    cancelWatch?.()
    const mine = current()
    if (!mine?.id || hidden()) return
    const quiet = now() - mine.heardAt
    if (quiet >= SILENT_MS) return onSilent()
    const mayAsk = mine.video && mine.profile !== 'idle' && !mine.askedKey
    if (mayAsk && quiet >= ASK_KEY_MS) {
      mine.askedKey = true
      askKey()
      return watch()
    }
    cancelWatch = setTimer(watch, (mayAsk ? ASK_KEY_MS : SILENT_MS) - quiet)
  }

  return {
    watch,
    /** The silence starts over: the picture has its full time again. */
    restart(viewer: Viewer): void {
      viewer.heardAt = now()
      viewer.askedKey = false
    },
    stop(): void {
      cancelWatch?.()
    }
  }
}
