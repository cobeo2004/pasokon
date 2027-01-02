// The scenario's Snapshot: publishing it, finding and counting its computers, and what it refuses.

import type { OrcaWorkerApi } from 'orca/worker'
import type { Credential, Orphan, Snapshot, Space } from '../../src/protocol.ts'
import { errorText, fail } from '../../src/ui/core/result.ts'
import { SCENARIOS, type ScenarioName } from '../scenarios.ts'
import { createScript } from '../scripted.ts'

export type Time = { now: () => number; setTimer: (run: () => void, ms: number) => () => void }

export const AT_LIMIT = '3 computers are already running.'

export const unknown = () => fail('space_not_found', errorText('space_not_found'))
export const gone = () => fail('viewer_gone', errorText('viewer_gone'))
export const stale = () => fail('stale_lease', errorText('stale_lease'))

export const isUp = (s: Space) => s.status.kind === 'running' || s.status.kind === 'busy'

export function createState(orca: OrcaWorkerApi, time: Time) {
  // The rev starts at the clock, so a restarted worker is still ahead of what a surface holds.
  let state: Snapshot = { ...structuredClone<Snapshot>(SCENARIOS['agent-working']), rev: time.now() }
  let staleLeases = 0
  let offline = false
  /** A Snapshot that could not be posted while offline. */
  let unposted = false
  /** The saved logins and keys of a scenario that has a vault. */
  let credentials: Credential[] = []
  const script = createScript()

  /** A remote computer takes no place: it is not counted, or refused for the limit. */
  const running = () => state.spaces.filter((s) => isUp(s) && s.backend !== 'remote').length

  function publish(): void {
    state.running.count = running()
    state.rev++
    if (offline) unposted = true
    else orca.panels.post('state.changed', state)
  }

  return {
    script,
    /** The plugin's secrets, which hold what a saved credential's Show reads. */
    secrets: orca.secrets,
    now: () => time.now(),
    get credentials() {
      return credentials
    },
    set credentials(next: Credential[]) {
      credentials = next
    },
    get snapshot() {
      return state
    },
    get offline() {
      return offline
    },
    /** Back again, what changed meanwhile is posted. */
    setOffline(on: boolean): void {
      offline = on
      if (on || !unposted) return
      unposted = false
      publish()
    },
    /** The next `times` lease checks answer `stale_lease`. */
    staleFor(times: number): void {
      staleLeases = times
    },
    /** True when this lease check is one of those, which uses it up. */
    takeStale(): boolean {
      if (!(staleLeases > 0)) return false
      staleLeases--
      return true
    },
    /** The refusal a test asked for, as an answer. */
    refused() {
      const why = script.refusal()
      return why && fail(why.code, why.message)
    },
    find: (id: string) => state.spaces.find((s) => s.id === id),
    full: (backend: Space['backend']) => backend !== 'remote' && running() >= state.running.max,
    add(space: Space): void {
      state.spaces.push(space)
    },
    remove(space: Space): void {
      state.spaces = state.spaces.filter((s) => s !== space)
    },
    orphan: (runtimeId: string) => state.orphans.find((o) => o.runtimeId === runtimeId),
    forget(orphan: Orphan): void {
      state.orphans = state.orphans.filter((o) => o !== orphan)
    },
    /** Another scenario takes this one's place, with nothing refused. The rev carries on. */
    load(next: Snapshot): void {
      const seen = state.vault?.rev ?? 0
      state = { ...structuredClone<Snapshot>(next), rev: state.rev }
      // An open view asks for its list again.
      if (state.vault) state.vault.rev = Math.max(seen, state.vault.rev) + 1
      script.reset()
      staleLeases = 0
      offline = false
      unposted = false
    },
    setHealth(like: ScenarioName): void {
      state.health = structuredClone<Snapshot['health']>(SCENARIOS[like].health)
    },
    publish
  }
}

export type State = ReturnType<typeof createState>
