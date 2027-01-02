// The page key: a fresh secret at each worker start, checked on guarded requests.

import { randomBytes, timingSafeEqual } from 'node:crypto'
import type { OrcaWorkerApi } from 'orca/worker'
import { PAGE_KEY_SECRET } from '../protocol.ts'
import { realClock, type Clock } from './deps.ts'
import { LIMIT_MS, within } from './within.ts'

// true once the pages send the key.
export const PAGE_KEY_REQUIRED = false

export type PageKeyState = 'ok' | 'missing' | 'wrong' | 'unavailable'

export type PageKey = {
  start(): Promise<void>
  wait(): Promise<void>
  check(key: unknown): PageKeyState
  stop(): void
}

const RETRY_AFTER_MS = [1_000, 5_000] as const

export function createPageKey({
  orca,
  clock = realClock
}: {
  orca: OrcaWorkerApi
  clock?: Clock
}): PageKey {
  let generation = 0
  let current: string | null = null
  let ready = false
  let cancelRetry: (() => void) | null = null
  let attempt: Promise<void> = Promise.resolve()
  let settleAttempt: (() => void) | null = null

  function endAttempt(): void {
    const resolve = settleAttempt
    settleAttempt = null
    resolve?.()
  }

  function failed(gen: number, value: string, retry: number): void {
    if (gen !== generation) return
    ready = false
    const delay = RETRY_AFTER_MS[retry]
    if (delay === undefined) return
    cancelRetry?.()
    cancelRetry = clock.setTimer(() => {
      cancelRetry = null
      void write(gen, value, retry + 1)
    }, delay)
  }

  async function write(gen: number, value: string, retry: number): Promise<void> {
    if (gen !== generation) return
    let wrote = false
    try {
      await within(clock, () => orca.secrets.set(PAGE_KEY_SECRET, value))
      wrote = gen === generation
    } catch {
      wrote = false
    }
    if (gen !== generation) return
    if (wrote) {
      current = value
      ready = true
      endAttempt()
      return
    }
    failed(gen, value, retry)
    endAttempt()
  }

  function start(): Promise<void> {
    const gen = ++generation
    cancelRetry?.()
    cancelRetry = null
    endAttempt()
    current = null
    ready = false
    const value = randomBytes(32).toString('hex')
    attempt = new Promise<void>((resolve) => {
      settleAttempt = resolve
    })
    void (async () => {
      let protectedOk = false
      try {
        const answer = await within(clock, () => orca.host.call('secrets.protection'))
        protectedOk = gen === generation && answer.status === 'os-keyring'
      } catch {
        protectedOk = false
      }
      if (gen !== generation) return
      if (!protectedOk) {
        endAttempt()
        return
      }
      await write(gen, value, 0)
    })()
    return attempt
  }

  function wait(): Promise<void> {
    if (settleAttempt === null) return Promise.resolve()
    const pending = attempt
    return new Promise<void>((resolve) => {
      let done = false
      let cancel: (() => void) | null = null
      const finish = (): void => {
        if (done) return
        done = true
        cancel?.()
        cancel = null
        resolve()
      }
      cancel = clock.setTimer(finish, LIMIT_MS)
      void pending.then(finish, finish)
    })
  }

  function check(key: unknown): PageKeyState {
    if (!ready || current === null) return 'unavailable'
    if (key === undefined || key === null) return 'missing'
    if (typeof key !== 'string') return 'wrong'
    const given = Buffer.from(key, 'utf8')
    const stored = Buffer.from(current, 'utf8')
    if (given.length !== stored.length) return 'wrong'
    return timingSafeEqual(given, stored) ? 'ok' : 'wrong'
  }

  function stop(): void {
    generation += 1
    cancelRetry?.()
    cancelRetry = null
    current = null
    ready = false
    endAttempt()
  }

  return { start, wait, check, stop }
}
