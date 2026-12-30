// The request budget. Orca refuses `plugin.request` after about 120 calls in 10 s (measured), so
// input may use at most 100 of them and heartbeats get the rest.

export const PACING = {
  capacity: 20,
  refillPerSecond: 8,
  /** A batch of only pointer moves waits for this many tokens, so it never starves a click. */
  movesOnlyTokens: 10,
  movesOnlyGapMs: 125
} as const

const MS_PER_TOKEN = 1000 / PACING.refillPerSecond
const FULL = PACING.capacity * MS_PER_TOKEN

export class TokenBucket {
  private readonly now: () => number
  // Counted in milliseconds of refill, so with whole-millisecond clocks nothing drifts.
  private credit = FULL
  private at: number

  constructor(now: () => number) {
    this.now = now
    this.at = now()
  }

  private refill(): void {
    const time = this.now()
    this.credit = Math.min(FULL, this.credit + Math.max(0, time - this.at))
    this.at = time
  }

  take(): boolean {
    this.refill()
    if (this.credit < MS_PER_TOKEN) return false
    this.credit -= MS_PER_TOKEN
    return true
  }

  /** How long until `tokens` are there; 0 when they are. */
  msUntil(tokens: number): number {
    this.refill()
    return Math.max(0, Math.ceil(tokens * MS_PER_TOKEN - this.credit))
  }
}
