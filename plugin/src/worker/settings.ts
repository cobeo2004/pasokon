// The idleSuspendMinutes setting: a whole number from 1 to 1440, otherwise 30.

import type { OrcaWorkerApi } from 'orca/worker'

export const IDLE_KEY = 'idleSuspendMinutes'
export const DEFAULT_IDLE_MINUTES = 30
/** The daemon refuses to start with more. */
export const MAX_IDLE_MINUTES = 1440

export function normalizeIdleMinutes(value: unknown): number {
  return typeof value === 'number' && Number.isInteger(value) && value >= 1
    ? Math.min(value, MAX_IDLE_MINUTES)
    : DEFAULT_IDLE_MINUTES
}

export async function readIdleMinutes(orca: OrcaWorkerApi): Promise<number> {
  try {
    return normalizeIdleMinutes(await orca.settings.get(IDLE_KEY))
  } catch {
    return DEFAULT_IDLE_MINUTES
  }
}

export type IdleSetting = {
  minutes(): number
  stop(): void
}

export function watchIdleSetting(
  orca: OrcaWorkerApi,
  initial: number,
  onChanged: (minutes: number) => void
): IdleSetting {
  let minutes = initial
  const subscription = orca.settings.onDidChange(({ key }) => {
    if (key !== IDLE_KEY) return
    void orca.settings
      .get(IDLE_KEY)
      .then((value) => {
        const next = normalizeIdleMinutes(value)
        if (next === minutes) return
        minutes = next
        onChanged(next)
      })
      .catch(() => {})
  })
  return {
    minutes: () => minutes,
    stop: () => subscription.dispose()
  }
}
