// rev, joining posts, and state.get: the one place a Snapshot is posted to the UI.

import { PROTOCOL_VERSION, type Lease, type Orphan, type Snapshot, type Space, type Vault } from '../../protocol.ts'
import type { Deps } from '../deps.ts'

export const REST_GAP_MS = 500
export const ACTIVITY_GAP_MS = 30_000

export type PublisherParts = {
  health: Snapshot['health']
  spaces: Space[]
  orphans: Orphan[]
  focused: Snapshot['focused']
  running: { count: number; max: number }
  vault: Vault
}

export type Publisher = {
  apply(parts: PublisherParts): void
  get(): Snapshot
  peek(): Snapshot
  heartbeatRev(): number
  stop(): void
}

type Options = {
  deps: Deps
  post: (snapshot: Snapshot) => void
  initial: PublisherParts
  /** False while the lease-change post should take the normal 500 ms gap instead. */
  mayPostNow?: () => boolean
}

function deepEqual(a: unknown, b: unknown): boolean {
  if (a === b) return true
  if (typeof a !== 'object' || a === null || typeof b !== 'object' || b === null) return false
  if (Array.isArray(a) || Array.isArray(b)) {
    if (!Array.isArray(a) || !Array.isArray(b) || a.length !== b.length) return false
    for (let i = 0; i < a.length; i++) if (!deepEqual(a[i], b[i])) return false
    return true
  }
  const left = a as Record<string, unknown>
  const right = b as Record<string, unknown>
  const keys = Object.keys(left)
  if (keys.length !== Object.keys(right).length) return false
  for (const key of keys) {
    if (!Object.hasOwn(right, key)) return false
    if (!deepEqual(left[key], right[key])) return false
  }
  return true
}

function stripLease(lease: Lease): Lease {
  if (lease.owner === 'agent' && lease.agent) {
    return { ...lease, agent: { label: lease.agent.label, lastActionAt: 0 } }
  }
  return lease
}

function view(parts: PublisherParts, ignoreActivity: boolean): unknown {
  if (!ignoreActivity) return parts
  return {
    health: parts.health,
    spaces: parts.spaces.map((space) => ({
      ...space,
      lastActiveAt: 0,
      lease: stripLease(space.lease)
    })),
    orphans: parts.orphans,
    focused: parts.focused,
    running: parts.running,
    vault: parts.vault
  }
}

const partsEqual = (a: PublisherParts, b: PublisherParts, ignoreActivity: boolean): boolean =>
  deepEqual(view(a, ignoreActivity), view(b, ignoreActivity))

function leaseChanged(previous: PublisherParts, next: PublisherParts): boolean {
  const before = new Map(previous.spaces.map((space) => [space.id, stripLease(space.lease)]))
  const after = new Map(next.spaces.map((space) => [space.id, stripLease(space.lease)]))
  if (before.size !== after.size) return true
  for (const [id, lease] of after) {
    if (!before.has(id) || !deepEqual(before.get(id), lease)) return true
  }
  return false
}

export function createPublisher(options: Options): Publisher {
  const { deps } = options
  let counter = deps.clock.now()
  let currentRev = counter
  const initial: PublisherParts = options.initial
  let pending: PublisherParts = options.initial
  let lastPosted: Snapshot | null = null
  let lastPostedParts: PublisherParts | null = null
  let hostPosted = false
  let lastPostAt = Number.NEGATIVE_INFINITY
  let lastActivityPostAt = deps.clock.now()
  let cancelTimer: (() => void) | null = null
  let timerDueAt: number | null = null
  let stopped = false

  const snapshotOf = (parts: PublisherParts, rev: number): Snapshot => ({
    protocol: PROTOCOL_VERSION,
    rev,
    health: parts.health,
    spaces: parts.spaces,
    orphans: parts.orphans,
    focused: parts.focused,
    running: parts.running,
    vault: parts.vault
  })

  const clearTimer = (): void => {
    cancelTimer?.()
    cancelTimer = null
    timerDueAt = null
  }

  const postNow = (): void => {
    clearTimer()
    const rev = counter
    counter += 1
    currentRev = rev
    const snapshot = snapshotOf(pending, rev)
    lastPosted = snapshot
    lastPostedParts = pending
    hostPosted = true
    const now = deps.clock.now()
    lastPostAt = now
    lastActivityPostAt = now
    options.post(snapshot)
  }

  const scheduleAt = (due: number): void => {
    if (stopped) return
    const now = deps.clock.now()
    if (due <= now) {
      postNow()
      return
    }
    if (cancelTimer && timerDueAt === due) return
    clearTimer()
    timerDueAt = due
    cancelTimer = deps.clock.setTimer(() => {
      cancelTimer = null
      timerDueAt = null
      if (stopped) return
      postNow()
    }, due - now)
  }

  return {
    apply(parts) {
      if (stopped) return
      pending = parts
      const baseline = lastPostedParts ?? initial
      if (partsEqual(parts, baseline, false)) {
        clearTimer()
        return
      }
      if (partsEqual(parts, baseline, true)) {
        scheduleAt(lastActivityPostAt + ACTIVITY_GAP_MS)
        return
      }
      if (leaseChanged(baseline, parts)) {
        if (options.mayPostNow?.() ?? true) postNow()
        else scheduleAt(lastPostAt + REST_GAP_MS)
        return
      }
      scheduleAt(lastPostAt + REST_GAP_MS)
    },
    get() {
      if (!stopped) {
        const baseline = lastPostedParts
        if (!hostPosted || !baseline || !partsEqual(pending, baseline, false)) postNow()
      }
      return lastPosted ?? snapshotOf(initial, currentRev)
    },
    peek: () => snapshotOf(pending, currentRev),
    heartbeatRev: () => currentRev,
    stop() {
      stopped = true
      clearTimer()
    }
  }
}
