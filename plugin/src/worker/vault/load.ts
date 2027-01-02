// Loading the index: protection, reading, empty drafts, unfinished rows and the start retry.

import {
  emptyIndex, parseIndex, type IndexRow, type StoredIndex
} from './index-format.ts'
import { DRAFT_KEYS, type VaultStore } from './store.ts'
import type { VaultState } from './view.ts'

export type LoadHost = {
  store: VaultStore
  draftJobs: Map<string, string | null>
  isStopped(): boolean
  isOk(): boolean
  isPermanent(): boolean
  setMode(mode: VaultState): void
  setPermanent(): void
  rows(): IndexRow[]
  setRows(rows: IndexRow[]): void
  indexKnown(): boolean
  setIndexKnown(known: boolean): void
  refreshView(): void
  finishUnfinished(): Promise<boolean>
  syncWorkspaces(): Promise<void>
  needsCleanup(): boolean
  scheduleLoadRetry(): void
  scheduleCleanup(): void
  loadSucceeded(): void
  cancelLoadTimer(): void
  cancelCleanupTimer(): void
}

export async function ensureIndexLoaded(
  host: LoadHost
): Promise<'ok' | 'failed' | 'broken' | 'stopped'> {
  if (host.indexKnown()) return 'ok'
  if (host.isStopped()) return 'stopped'
  let text: string | null
  try {
    text = await host.store.getIndex()
  } catch {
    return 'failed'
  }
  if (host.isStopped()) return 'stopped'
  if (text === null) {
    host.setRows([])
    host.setIndexKnown(true)
    host.refreshView()
    return 'ok'
  }
  const parsed = parseIndex(text)
  if (parsed === null) {
    host.setRows([])
    host.setIndexKnown(true)
    host.setPermanent()
    host.setMode('unavailable')
    host.cancelLoadTimer()
    host.cancelCleanupTimer()
    host.refreshView()
    return 'broken'
  }
  host.setRows(parsed.rows)
  host.setIndexKnown(true)
  host.refreshView()
  return 'ok'
}

export async function loadVault(host: LoadHost): Promise<void> {
  if (host.isStopped() || host.isOk() || host.isPermanent()) return
  const protection = await host.store.protection()
  if (host.isStopped()) return
  if (protection === 'unavailable') {
    host.setPermanent()
    host.setMode('unavailable')
    host.cancelLoadTimer()
    host.refreshView()
    return
  }
  if (protection === 'failed') {
    host.setMode('unavailable')
    host.refreshView()
    host.scheduleLoadRetry()
    return
  }
  let text: string | null
  try {
    text = await host.store.getIndex()
  } catch {
    if (host.isStopped()) return
    host.setMode('unavailable')
    host.refreshView()
    host.scheduleLoadRetry()
    return
  }
  if (host.isStopped()) return
  let parsed: StoredIndex
  if (text === null) parsed = emptyIndex()
  else {
    const checked = parseIndex(text)
    if (checked === null) {
      host.setPermanent()
      host.setMode('unavailable')
      host.setRows([])
      host.setIndexKnown(true)
      host.cancelCleanupTimer()
      host.refreshView()
      return
    }
    parsed = checked
  }
  host.setRows(parsed.rows)
  host.setIndexKnown(true)
  const failedKeys: string[] = []
  for (const key of DRAFT_KEYS) {
    if (host.isStopped()) return
    try {
      await host.store.deleteDraft(key)
    } catch {
      failedKeys.push(key)
      continue
    }
    if (host.isStopped()) return
  }
  for (const key of failedKeys) host.draftJobs.set(key, null)
  if (host.rows().some((row) => row.state === 'deleting' || row.pending !== null)) {
    await host.finishUnfinished()
    if (host.isStopped()) return
  }
  host.setMode('ok')
  host.loadSucceeded()
  await host.syncWorkspaces()
  if (host.isStopped()) return
  host.refreshView()
  if (host.needsCleanup()) host.scheduleCleanup()
}
