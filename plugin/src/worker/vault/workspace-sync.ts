// Workspace ids into saved workspace names, and renaming rows when Orca's list changes.

import type { Failure } from '../../protocol.ts'
import type { IndexRow, SavedRow } from './index-format.ts'
import { INDEX_MAX_CHARS, serializeIndex } from './index-format.ts'
import type { VaultContext } from './context.ts'
import { NEEDS_SECRETS_MESSAGE } from '../requests/page-guard.ts'
import { within } from '../within.ts'

export type WorkspaceResolution =
  | { ok: true; workspace: { id: string; name: string } | null }
  | { ok: false; error: Failure }

export async function resolveWorkspace(
  ctx: VaultContext,
  workspaceId: string | null,
  existing: SavedRow | null
): Promise<WorkspaceResolution> {
  if (workspaceId === null) return { ok: true, workspace: null }
  const saved: { id: string; name: string } | null =
    existing?.workspace && existing.workspace.id === workspaceId ? existing.workspace : null
  let local = ctx.workspaces.findLocal(workspaceId)
  if (local === null && saved === null) {
    // Every other vault request waits behind this one, so a list that never comes must not hold it.
    await within(ctx.clock, () => ctx.workspaces.refresh()).catch(() => null)
    if (ctx.isStopped()) {
      return {
        ok: false,
        error: { code: 'not_supported', message: NEEDS_SECRETS_MESSAGE }
      }
    }
    local = ctx.workspaces.findLocal(workspaceId)
  }
  if (local !== null) return { ok: true, workspace: { id: local.id, name: local.name } }
  if (saved !== null) return { ok: true, workspace: { id: saved.id, name: saved.name } }
  return {
    ok: false,
    error: {
      code: 'invalid_input',
      message: 'workspaceId must be a local workspace or the one already saved.'
    }
  }
}

export async function syncWorkspaceNames(ctx: VaultContext): Promise<void> {
  if (ctx.isStopped() || ctx.mode() !== 'ok') return
  if (!ctx.indexKnown()) {
    const loaded = await ctx.ensureIndexLoaded()
    if (loaded === 'stopped' || loaded === 'broken') return
    if (loaded !== 'ok') {
      ctx.scheduleCleanup()
      return
    }
  }
  const latest = ctx.workspaces.latest()
  if (latest !== null) {
    const names = new Map(latest.workspaces.map((row) => [row.id, row.name]))
    const rows = ctx.rows()
    let changed = false
    const nextRows: IndexRow[] = rows.map((row) => {
      if (row.state !== 'saved' || row.workspace === null) return row
      const name = names.get(row.workspace.id)
      if (name === undefined || name === row.workspace.name) return row
      changed = true
      return { ...row, workspace: { id: row.workspace.id, name } }
    })
    const text = changed ? serializeIndex({ v: 1, rows: nextRows }) : ''
    // Names that don't fit are left as they were.
    if (changed && text.length <= INDEX_MAX_CHARS) {
      if (ctx.isStopped()) return
      try {
        await ctx.store.setIndex(text)
      } catch {
        ctx.setIndexKnown(false)
        ctx.scheduleCleanup()
        ctx.refreshView()
        return
      }
      if (ctx.isStopped()) return
      ctx.setRows(nextRows)
      ctx.setIndexKnown(true)
    }
  }
  ctx.refreshView()
}
