// The page key: a fresh secret at each worker start, checked on guarded requests.

import { randomBytes, timingSafeEqual } from 'node:crypto'
import type { OrcaWorkerApi } from 'orca/worker'
import { PAGE_KEY_SECRET } from '../protocol.ts'
import { realClock, type Clock } from './deps.ts'
import { LIMIT_MS, within } from './within.ts'

/** A request only a person may make is refused without the key, wherever Orca can keep one. */
export const PAGE_KEY_REQUIRED = true

export type PageKeyState = 'ok' | 'missing' | 'wrong' | 'unavailable'

/** Reading the key back: a page can read it, the store is only slower than `HELD_MS`, or it failed. */
export type KeyRead = 'held' | 'slow' | 'failed'

export type PageKey = {
  start(): Promise<void>
  wait(): Promise<void>
  check(key: unknown): PageKeyState
  /** Whether the store holds the key now, so that a page can read it. Puts a lost key back. */
  held(): Promise<KeyRead>
  stop(): void
}

// The last one repeats: a store that works again closes the soft requests again.
const RETRY_AFTER_MS = [1_000, 5_000, 30_000] as const
// Shorter than the page's own 2 s for a read, so a store too slow for the page is too slow here.
const HELD_MS = 1_000
/** How long a page waits for its own read. */
const PAGE_READ_MS = 2_000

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
  let looking: Promise<KeyRead> | null = null
  /** When the oldest call to the store that is still unanswered began. */
  let unansweredSince: number | null = null

  function endAttempt(): void {
    const resolve = settleAttempt
    settleAttempt = null
    resolve?.()
  }

  function failed(gen: number, value: string, retry: number): void {
    const delay = RETRY_AFTER_MS[Math.min(retry, RETRY_AFTER_MS.length - 1)]!
    cancelRetry?.()
    cancelRetry = clock.setTimer(() => {
      cancelRetry = null
      void write(gen, value, retry + 1)
    }, delay)
  }

  async function write(gen: number, value: string, retry: number): Promise<void> {
    let result: 'written' | 'failed' | 'never' = 'failed'
    try {
      const answer = await within(clock, () => orca.host.call('secrets.protection'))
      if (gen !== generation) return
      if (answer.status !== 'os-keyring') result = 'never'
      else {
        await within(clock, () => orca.secrets.set(PAGE_KEY_SECRET, value))
        result = 'written'
      }
    } catch {
      result = 'failed'
    }
    if (gen !== generation) return
    if (result === 'written') {
      current = value
      ready = true
    } else if (result === 'failed') failed(gen, value, retry)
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
    void write(gen, value, 0)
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

  async function look(): Promise<KeyRead> {
    const gen = generation
    const value = current
    if (value === null) return 'failed'
    // `within` rejects alike for a refusal and for time running out, so a refusal is noted here.
    let refused = false
    const ask = <T>(work: () => Promise<T>): Promise<T> =>
      within(clock, async () => {
        unansweredSince ??= clock.now()
        try {
          return await work()
        } catch (error) {
          refused = true
          throw error
        } finally {
          unansweredSince = null
        }
      }, HELD_MS)
    try {
      const stored = await ask(() => orca.secrets.get(PAGE_KEY_SECRET))
      if (gen === generation && stored !== value) await ask(() => orca.secrets.set(PAGE_KEY_SECRET, value))
      return 'held'
    } catch {
      // A newer start has its own key: pressing again reads that one.
      if (gen !== generation) return 'held'
      // Unanswered for longer than a page waits: no page gets the key from this store.
      const hangs = unansweredSince !== null && clock.now() - unansweredSince >= PAGE_READ_MS
      return refused || hangs ? 'failed' : 'slow'
    }
  }

  function held(): Promise<KeyRead> {
    looking ??= look().finally(() => { looking = null })
    return looking
  }

  function stop(): void {
    generation += 1
    cancelRetry?.()
    cancelRetry = null
    current = null
    ready = false
    endAttempt()
  }

  return { start, wait, check, held, stop }
}
