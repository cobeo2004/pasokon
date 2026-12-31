// Whether pasokon has only just stopped being ready. A restart of its service takes a few seconds,
// so for that long the page stays as it is and the picture says it is checking (ui-plan section 8).
// What may be done still goes by the health itself, at once: this is about what is drawn.

import type { Snapshot } from '../../../protocol.ts'

export const SETTLING_MS = 3_000

export function createSettling({
  setTimer,
  changed
}: {
  setTimer: (run: () => void, ms: number) => () => void
  /** The 3 s have passed: draw again. */
  changed: () => void
}) {
  /** Health was `ok` when last seen. A page it never was has nothing to stay as. */
  let ok = false
  let cancel: (() => void) | undefined

  function stop(): void {
    cancel?.()
    cancel = undefined
  }

  return {
    /** From each Snapshot. */
    seen(health: Snapshot['health']['state']): void {
      const left = ok && health !== 'ok'
      ok = health === 'ok'
      if (ok) stop()
      if (!left) return
      cancel = setTimer(() => {
        cancel = undefined
        changed()
      }, SETTLING_MS)
    },
    get on() {
      return cancel !== undefined
    },
    stop
  }
}
