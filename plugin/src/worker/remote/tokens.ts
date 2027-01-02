// Gives saved remote tokens to each service run and removes tokens of computers that left.

import type { Client } from '../daemon/client.ts'
import type { DaemonSnapshot } from '../state/map.ts'
import type { TokenStore } from './store.ts'

export type RemoteTokens = {
  ready(): void
  create<T extends { spaceId: string } | null>(run: () => Promise<T>): Promise<T>
  snapshot(wire: DaemonSnapshot): void
  stop(): void
}

export function createRemoteTokens({
  client,
  store
}: {
  client: Client
  store: TokenStore
}): RemoteTokens {
  let stopped = false
  let run = 0
  let sent = new Set<string>()
  let sending = new Set<string>()
  let fresh = new Set<string>()
  let creating = 0
  let latest: DaemonSnapshot | null = null
  let cleanedKey: string | null = null

  const remoteIds = (wire: DaemonSnapshot): string[] =>
    wire.spaces.filter((space) => space.backend === 'remote').map((space) => space.id)

  const showsRemote = (wire: DaemonSnapshot | null, id: string): boolean =>
    wire !== null && wire.spaces.some((space) => space.id === id && space.backend === 'remote')

  async function sendOne(
    id: string,
    myRun: number,
    mySent: Set<string>,
    mySending: Set<string>
  ): Promise<void> {
    const live = (): boolean => !stopped && myRun === run
    const release = (): void => {
      if (live()) mySending.delete(id)
    }
    try {
      let token: string | null
      try {
        token = await store.get(id)
      } catch {
        release()
        return
      }
      if (!live()) return
      if (mySent.has(id)) {
        release()
        return
      }
      if (!showsRemote(latest, id)) {
        release()
        return
      }
      if (token === null && creating > 0) {
        release()
        return
      }
      const answer = await client.put(`/spaces/${encodeURIComponent(id)}/token`, { token })
      if (!live()) return
      if (answer.ok) mySent.add(id)
      release()
    } catch {
      release()
    }
  }

  function scan(wire: DaemonSnapshot | null, myRun: number): void {
    if (stopped || myRun !== run || wire === null) return
    const shown = new Set(wire.spaces.map((space) => space.id))
    for (const id of [...fresh]) {
      if (shown.has(id)) fresh.delete(id)
    }
    if (creating === 0 && wire.stateSetAside !== true) {
      const keep = new Set<string>(fresh)
      for (const id of remoteIds(wire)) keep.add(id)
      const key = [...keep].sort().join('\n')
      if (key !== cleanedKey) {
        cleanedKey = key
        void store
          .keep(keep, () => !stopped && myRun === run)
          .catch(() => {
            if (myRun === run && cleanedKey === key) cleanedKey = null
          })
      }
    }
    const mySent = sent
    const mySending = sending
    for (const id of remoteIds(wire)) {
      if (mySent.has(id) || mySending.has(id)) continue
      mySending.add(id)
      void sendOne(id, myRun, mySent, mySending)
    }
  }

  return {
    ready() {
      run += 1
      sent = new Set()
      sending = new Set()
      // Every computer of an older run is in this run's first snapshot, or gone.
      fresh = new Set()
      latest = null
      cleanedKey = null
    },
    async create<T extends { spaceId: string } | null>(runCreate: () => Promise<T>): Promise<T> {
      creating += 1
      const myRun = run
      try {
        const created = await runCreate()
        if (created !== null && !stopped && myRun === run) {
          sent.add(created.spaceId)
          fresh.add(created.spaceId)
        }
        return created
      } finally {
        creating -= 1
        cleanedKey = null
        if (creating === 0 && !stopped) scan(latest, run)
      }
    },
    snapshot(wire: DaemonSnapshot): void {
      if (stopped) return
      latest = wire
      scan(wire, run)
    },
    stop(): void {
      stopped = true
      run += 1
      latest = null
    }
  }
}
