// What the vault's operations share: store, clock, workspaces and the live index state.

import type { Vault } from '../../protocol.ts'
import type { Clock } from '../deps.ts'
import type { Workspaces } from '../workspaces/list.ts'
import type { IndexRow } from './index-format.ts'
import type { VaultStore } from './store.ts'

export type VaultMode = Vault['state']

export type VaultContext = {
  store: VaultStore
  clock: Clock
  workspaces: Workspaces
  isStopped(): boolean
  mode(): VaultMode
  setMode(mode: VaultMode): void
  rows(): IndexRow[]
  setRows(rows: IndexRow[]): void
  indexKnown(): boolean
  setIndexKnown(known: boolean): void
  draftJobs: Map<string, string | null>
  refreshView(): void
  ensureIndexLoaded(): Promise<'ok' | 'failed' | 'broken' | 'stopped'>
  prepareRequest(): Promise<'ok' | 'failed' | 'broken' | 'stopped'>
  scheduleCleanup(): void
  clearCleanupIfDone(): void
  needsCleanup(): boolean
  serial<T>(work: () => Promise<T>): Promise<T>
}
