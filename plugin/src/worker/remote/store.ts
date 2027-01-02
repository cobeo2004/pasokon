// The saved remote-computer tokens: one Orca secret, read and changed one job at a time.

import type { OrcaWorkerApi } from 'orca/worker'
import { realClock, type Clock } from '../deps.ts'

export const REMOTE_TOKENS_KEY = 'remoteTokens'
const LIMIT_MS = 3_000
const UNAVAILABLE = new Error('Orca could not use its secrets.')

export type TokenStore = {
  protected(): Promise<boolean>
  get(id: string): Promise<string | null>
  save(id: string, token: string): Promise<void>
  keep(ids: ReadonlySet<string>, alive?: () => boolean): Promise<void>
}

export function parseTokens(text: unknown): Record<string, string> {
  if (typeof text !== 'string') return {}
  let value: unknown
  try {
    value = JSON.parse(text)
  } catch {
    return {}
  }
  if (value === null || typeof value !== 'object' || Array.isArray(value)) return {}
  const tokens: Record<string, string> = {}
  for (const [id, token] of Object.entries(value as Record<string, unknown>)) {
    if (typeof token !== 'string') return {}
    tokens[id] = token
  }
  return tokens
}

type Work<T> = (alive: () => boolean) => Promise<T> | T

function within<T>(clock: Clock, work: Work<T>): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    let done = false
    let cancel: (() => void) | null = null
    const finish = (ok: boolean, value?: T): void => {
      if (done) return
      done = true
      cancel?.()
      cancel = null
      if (ok) resolve(value as T)
      else reject(UNAVAILABLE)
    }
    cancel = clock.setTimer(() => finish(false), LIMIT_MS)
    Promise.resolve()
      .then(() => work(() => !done))
      .then(
        (value) => finish(true, value),
        () => finish(false)
      )
  })
}

export function createTokenStore(orca: OrcaWorkerApi, clock: Clock = realClock): TokenStore {
  let queue: Promise<unknown> = Promise.resolve()

  const serial = <T>(work: () => Promise<T>): Promise<T> => {
    const next = queue.then(work, work)
    queue = next.then(() => undefined, () => undefined)
    return next
  }

  async function isProtected(): Promise<boolean> {
    try {
      const answer = await within(clock, () => orca.host.call('secrets.protection'))
      return answer.status === 'os-keyring'
    } catch {
      return false
    }
  }

  const get = (id: string): Promise<string | null> =>
    serial(() =>
      within(clock, async (alive) => {
        const text = await orca.secrets.get(REMOTE_TOKENS_KEY)
        if (!alive()) return null
        return parseTokens(text)[id] ?? null
      })
    )

  const save = (id: string, token: string): Promise<void> =>
    serial(() =>
      within(clock, async (alive) => {
        const text = await orca.secrets.get(REMOTE_TOKENS_KEY)
        if (!alive()) return
        const tokens = parseTokens(text)
        tokens[id] = token
        await orca.secrets.set(REMOTE_TOKENS_KEY, JSON.stringify(tokens))
      })
    )

  const keep = (ids: ReadonlySet<string>, alive: () => boolean = () => true): Promise<void> =>
    serial(() =>
      within(clock, async (stillAlive) => {
        const text = await orca.secrets.get(REMOTE_TOKENS_KEY)
        if (!stillAlive() || !alive()) return
        const tokens = parseTokens(text)
        const kept: Record<string, string> = {}
        let changed = false
        for (const [id, token] of Object.entries(tokens)) {
          if (ids.has(id)) kept[id] = token
          else changed = true
        }
        if (!changed || !alive()) return
        if (Object.keys(kept).length === 0) {
          await orca.secrets.delete(REMOTE_TOKENS_KEY)
          return
        }
        await orca.secrets.set(REMOTE_TOKENS_KEY, JSON.stringify(kept))
      })
    )

  return {
    protected: () => isProtected(),
    get,
    save,
    keep
  }
}
