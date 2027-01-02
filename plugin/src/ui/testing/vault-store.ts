// The secret store as the page's vault code sees it, in memory: it notes each call, can be made to
// fail, to hold its reads, or to have another window write over what was just written.

type Call = 'read' | 'write' | 'delete'

export function vaultStore() {
  const kept = new Map<string, string>()
  /** `read draft:0`, in order. Keys only, never what they hold. */
  const log: string[] = []
  const failing = new Map<Call, number>()
  let held: (() => void)[] | null = null
  let meddling: { writes: number; run: (key: string) => void } | null = null

  function note(call: Call, key: string): void {
    log.push(`${call} ${key}`)
    const left = failing.get(call)
    if (!left) return
    failing.set(call, left - 1)
    throw new Error('the store failed')
  }

  return {
    kept,
    log,
    async readSecret(key: string): Promise<string | null> {
      note('read', key)
      if (held) await new Promise<void>((resolve) => held!.push(resolve))
      return kept.get(key) ?? null
    },
    async writeSecret(key: string, text: string): Promise<void> {
      note('write', key)
      kept.set(key, text)
      if (!meddling) return
      const { run } = meddling
      if (--meddling.writes === 0) meddling = null
      run(key)
    },
    async deleteSecret(key: string): Promise<void> {
      note('delete', key)
      kept.delete(key)
    },
    /** The next `times` calls of this kind reject; all of them without it. */
    fail(call: Call, times = Infinity): void {
      failing.set(call, times)
    },
    /** Runs after each of the next `writes` writes. */
    afterWrite(writes: number, run: (key: string) => void): void {
      meddling = { writes, run }
    },
    holdReads: () => void (held = []),
    releaseReads(): void {
      held?.forEach((resolve) => resolve())
      held = null
    }
  }
}
