// The long poll of the daemon snapshot: get it once, then wait for changes and retry after 1 s.

import type { Deps } from '../deps.ts'
import type { DaemonSnapshot } from '../state/map.ts'
import { TIMEOUTS, type Client } from './client.ts'

const WAIT_MS = 25_000
const RETRY_MS = 1_000

export type WatchOptions = {
  client: Client
  deps: Deps
  onSnapshot: (version: number, snapshot: DaemonSnapshot) => void
}

export type Watcher = {
  stop(): void
  force(): Promise<void>
}

function parseAnswer(body: unknown): { version: number; snapshot: DaemonSnapshot } | null {
  if (!body || typeof body !== 'object') return null
  const { version, snapshot } = body as { version?: unknown; snapshot?: unknown }
  if (typeof version !== 'number' || !Number.isFinite(version) || version < 0) return null
  if (!snapshot || typeof snapshot !== 'object') return null
  const record = snapshot as Record<string, unknown>
  if (!Array.isArray(record.spaces) || !Array.isArray(record.orphans)) return null
  if (typeof record.running !== 'number' || typeof record.maxRunning !== 'number') return null
  if (!(record.backendError === null || typeof record.backendError === 'string')) return null
  return { version, snapshot: snapshot as DaemonSnapshot }
}

export function startWatch(options: WatchOptions): Watcher {
  const { client, deps } = options
  let stopped = false
  let after: number | null = null
  let lastVersion = -1
  let cancelDelay: (() => void) | null = null
  let wakeDelay: (() => void) | null = null

  const wait = (ms: number): Promise<void> =>
    new Promise<void>((resolve) => {
      wakeDelay = resolve
      cancelDelay = deps.clock.setTimer(() => {
        cancelDelay = null
        wakeDelay = null
        resolve()
      }, ms)
    })

  const cancelWait = (): void => {
    cancelDelay?.()
    cancelDelay = null
    const wake = wakeDelay
    wakeDelay = null
    wake?.()
  }

  const deliver = (parsed: { version: number; snapshot: DaemonSnapshot }): void => {
    if (parsed.version < lastVersion) return
    lastVersion = parsed.version
    if (after === null || parsed.version > after) after = parsed.version
    options.onSnapshot(parsed.version, parsed.snapshot)
  }

  async function loop(): Promise<void> {
    while (!stopped) {
      const path = after === null ? '/snapshot' : `/snapshot?after=${after}&waitMs=${WAIT_MS}`
      const timeout = after === null ? TIMEOUTS.rest : TIMEOUTS.poll
      const answer = await client.get(path, timeout)
      if (stopped) return
      let good = false
      if (answer.ok) {
        const parsed = parseAnswer(answer.body)
        if (parsed) {
          deliver(parsed)
          good = true
        }
      }
      if (!good) {
        await wait(RETRY_MS)
        if (stopped) return
      }
    }
  }

  void loop()

  return {
    stop() {
      stopped = true
      cancelWait()
    },
    async force() {
      if (stopped) return
      const answer = await client.get('/snapshot', TIMEOUTS.rest)
      if (stopped || !answer.ok) return
      const parsed = parseAnswer(answer.body)
      if (parsed) deliver(parsed)
    }
  }
}
