// A clock and timers for tests: time moves only when a test says so, so nothing sleeps.

/** Lets promise chains that are already resolved run to their end. */
export async function settle(): Promise<void> {
  for (let i = 0; i < 30; i++) await null
}

export function fakeClock(start = 0) {
  let time = start
  let nextId = 0
  const timers = new Map<number, { at: number; run: () => void }>()
  return {
    now: () => time,
    setTimer(run: () => void, ms: number): () => void {
      const id = nextId++
      timers.set(id, { at: time + ms, run })
      return () => void timers.delete(id)
    },
    /** Timers still waiting. */
    pending: () => timers.size,
    /** Moves time on, running each due timer in order (then in the order it was set). */
    async advance(ms: number): Promise<void> {
      const end = time + ms
      for (;;) {
        await settle()
        let next: [number, { at: number; run: () => void }] | null = null
        for (const entry of timers) if (entry[1].at <= end && (!next || entry[1].at < next[1].at)) next = entry
        if (!next) break
        timers.delete(next[0])
        time = next[1].at
        next[1].run()
      }
      time = end
      await settle()
    }
  }
}
