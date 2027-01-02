// Finishing unfinished rows and emptying draft keys, one store step at a time.

import type { VaultStore } from './store.ts'
import type { IndexRow, SavedRow } from './index-format.ts'
import { serializeIndex } from './index-format.ts'
import { parseDraft, storedSecretText } from './secret-fields.ts'

export type FinishResult = { ok: boolean; rows: IndexRow[]; indexLost: boolean }

export async function finishUnfinishedRows({
  store,
  isStopped,
  rows,
  deletingIds
}: {
  store: VaultStore
  isStopped: () => boolean
  rows: IndexRow[]
  /** Only these deleting rows when finishing one delete's tail; all deleting rows otherwise. */
  deletingIds?: ReadonlySet<string>
}): Promise<FinishResult> {
  let current = rows
  const pendingRows = current.filter(
    (row): row is SavedRow => row.state === 'saved' && row.pending !== null
  )
  if (pendingRows.length > 0) {
    const written = new Set<string>()
    for (const row of pendingRows) {
      if (isStopped()) return { ok: false, rows: current, indexLost: false }
      try {
        await store.setSecret(row.id, storedSecretText(row.pending!))
      } catch {
        return { ok: false, rows: current, indexLost: false }
      }
      if (isStopped()) return { ok: false, rows: current, indexLost: false }
      written.add(row.id)
    }
    const nextRows = current.map((row) =>
      row.state === 'saved' && written.has(row.id) ? { ...row, pending: null } : row
    )
    if (isStopped()) return { ok: false, rows: current, indexLost: false }
    try {
      await store.setIndex(serializeIndex({ v: 1, rows: nextRows }))
    } catch {
      return { ok: false, rows: current, indexLost: true }
    }
    if (isStopped()) return { ok: false, rows: current, indexLost: false }
    current = nextRows
  }
  const ids = new Set(
    current
      .filter(
        (row) =>
          row.state === 'deleting' && (deletingIds === undefined || deletingIds.has(row.id))
      )
      .map((row) => row.id)
  )
  if (ids.size > 0) {
    for (const id of ids) {
      if (isStopped()) return { ok: false, rows: current, indexLost: false }
      try {
        await store.deleteSecret(id)
      } catch {
        return { ok: false, rows: current, indexLost: false }
      }
      if (isStopped()) return { ok: false, rows: current, indexLost: false }
    }
    const nextRows = current.filter((row) => !(row.state === 'deleting' && ids.has(row.id)))
    if (isStopped()) return { ok: false, rows: current, indexLost: false }
    try {
      await store.setIndex(serializeIndex({ v: 1, rows: nextRows }))
    } catch {
      return { ok: false, rows: current, indexLost: true }
    }
    if (isStopped()) return { ok: false, rows: current, indexLost: false }
    current = nextRows
  }
  return { ok: true, rows: current, indexLost: false }
}

export async function runDraftJobs({
  store,
  jobs,
  startedAt,
  isStopped
}: {
  store: VaultStore
  jobs: Map<string, string | null>
  /** A null job empties its key, except of a draft a page wrote after this. */
  startedAt: number
  isStopped: () => boolean
}): Promise<boolean> {
  let ok = true
  for (const [key, expected] of [...jobs]) {
    if (isStopped()) return false
    if (expected === null) {
      try {
        const at = parseDraft(await store.getDraft(key))?.at
        if (isStopped()) return false
        if (at === undefined || at < startedAt) await store.deleteDraft(key)
      } catch {
        ok = false
        continue
      }
      if (isStopped()) return false
      if (jobs.get(key) === null) jobs.delete(key)
      continue
    }
    let text: string | null
    try {
      text = await store.getDraft(key)
    } catch {
      ok = false
      continue
    }
    if (isStopped()) return false
    const draft = parseDraft(text)
    if (draft === null || draft.id !== expected) {
      if (jobs.get(key) === expected) jobs.delete(key)
      continue
    }
    try {
      await store.deleteDraft(key)
    } catch {
      ok = false
      continue
    }
    if (isStopped()) return false
    if (jobs.get(key) === expected) jobs.delete(key)
  }
  return ok
}
