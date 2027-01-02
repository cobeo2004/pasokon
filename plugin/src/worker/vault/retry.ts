// The vault's load and cleanup retry timers: 1 s, 5 s, then every 30 s.

import type { Clock } from '../deps.ts'

const RETRY_AFTER_MS = [1_000, 5_000, 30_000] as const

export type RetryTimers = {
  scheduleLoadRetry(): void
  scheduleCleanup(): void
  clearCleanupIfDone(): void
  loadSucceeded(): void
  cancelLoadTimer(): void
  cancelCleanupTimer(): void
  stop(): void
}

export function createRetry({
  clock,
  isStopped,
  isOk,
  isPermanent,
  needsCleanup,
  runLoad,
  runCleanup
}: {
  clock: Clock
  isStopped: () => boolean
  isOk: () => boolean
  isPermanent: () => boolean
  needsCleanup: () => boolean
  runLoad: () => void
  runCleanup: () => void
}): RetryTimers {
  let loadTimer: (() => void) | null = null
  let loadRetries = 0
  let cleanupTimer: (() => void) | null = null
  let cleanupRetries = 0

  const cancelLoadTimer = (): void => {
    loadTimer?.()
    loadTimer = null
  }
  const cancelCleanupTimer = (): void => {
    cleanupTimer?.()
    cleanupTimer = null
  }

  const timers: RetryTimers = {
    cancelLoadTimer,
    cancelCleanupTimer,
    scheduleLoadRetry() {
      if (isStopped() || isPermanent() || loadTimer !== null) return
      const delay = RETRY_AFTER_MS[Math.min(loadRetries, RETRY_AFTER_MS.length - 1)]!
      loadRetries += 1
      loadTimer = clock.setTimer(() => {
        loadTimer = null
        if (!isStopped()) runLoad()
      }, delay)
    },
    scheduleCleanup() {
      if (isStopped() || cleanupTimer !== null || !isOk() || !needsCleanup()) return
      const delay = RETRY_AFTER_MS[Math.min(cleanupRetries, RETRY_AFTER_MS.length - 1)]!
      cleanupRetries += 1
      cleanupTimer = clock.setTimer(() => {
        cleanupTimer = null
        if (!isStopped()) runCleanup()
      }, delay)
    },
    clearCleanupIfDone() {
      if (needsCleanup()) return
      cancelCleanupTimer()
      cleanupRetries = 0
    },
    loadSucceeded() {
      loadRetries = 0
    },
    stop() {
      cancelLoadTimer()
      cancelCleanupTimer()
    }
  }
  return timers
}
