// The idle setting: how long before an unused computer is suspended, which the picture's words name.

import type { Bridge } from './bridge.ts'

const IDLE_SETTING = 'idleSuspendMinutes'

export function createIdleSetting(bridge: Bridge, { changed, isDisposed }: { changed: () => void; isDisposed: () => boolean }) {
  let minutes: number | null = null

  function read(): void {
    const apply = (value: unknown) => {
      const next = typeof value === 'number' && Number.isInteger(value) && value > 0 ? value : null
      if (next === minutes || isDisposed()) return
      minutes = next
      changed()
    }
    // Without the capability the sentence does not name a time.
    bridge.setting(IDLE_SETTING).then(apply, () => apply(null))
  }

  return {
    get minutes() {
      return minutes
    },
    read,
    /** Reads it again each time the settings change. */
    follow: () => bridge.onSettings(read)
  }
}
