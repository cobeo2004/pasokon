// One promise with a time limit through the worker clock, shared by secrets and the page key.

import type { Clock } from './deps.ts'

export const LIMIT_MS = 3_000
export const SECRETS_UNAVAILABLE = new Error('Orca could not use its secrets.')

export function within<T>(
  clock: Clock,
  work: (alive: () => boolean) => Promise<T> | T,
  limitMs: number = LIMIT_MS
): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    let done = false
    let cancel: (() => void) | null = null
    const finish = (ok: boolean, value?: T): void => {
      if (done) return
      done = true
      cancel?.()
      cancel = null
      if (ok) resolve(value as T)
      else reject(SECRETS_UNAVAILABLE)
    }
    cancel = clock.setTimer(() => finish(false), limitMs)
    Promise.resolve()
      .then(() => work(() => !done))
      .then(
        (value) => finish(true, value),
        () => finish(false)
      )
  })
}
