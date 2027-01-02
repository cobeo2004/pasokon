// credential.leftOver: keep or delete the credentials of a workspace Orca no longer lists.

import type { Result } from '../../protocol.ts'
import { done, errorText, fail } from '../../ui/core/result.ts'
import { NEEDS_SECRETS_MESSAGE } from '../requests/page-guard.ts'
import { finishUnfinishedRows } from './cleanup.ts'
import type { VaultContext } from './context.ts'
import type { ListResult } from '../workspaces/list.ts'
import { serializeIndex, type IndexRow } from './index-format.ts'

const needsSecrets = <T = never>(): Result<T> =>
  fail<T>('not_supported', NEEDS_SECRETS_MESSAGE)

export async function leftOverRequest(
  ctx: VaultContext,
  workspaceId: string,
  op: 'keep' | 'delete'
): Promise<Result> {
  if (ctx.mode() === 'starting') return fail('not_ready', errorText('not_ready'))
  if (ctx.mode() === 'unavailable') return needsSecrets()
  if (ctx.isStopped()) return needsSecrets()
  let listed: ListResult | null = null
  try {
    listed = await ctx.workspaces.refresh()
  } catch {
    listed = null
  }
  if (ctx.isStopped()) return needsSecrets()
  // An empty list can be Orca still loading, and a delete can't be taken back.
  if (listed === null || listed.truncated || listed.workspaces.length === 0) {
    return fail('backend_failed', errorText('backend_failed'))
  }
  if (listed.workspaces.some((row) => row.id === workspaceId)) {
    return fail('invalid_input', 'workspaceId is still a workspace.')
  }
  return ctx.serial(async (): Promise<Result> => {
    if (ctx.mode() !== 'ok') return needsSecrets()
    if (ctx.isStopped()) return needsSecrets()
    const prep = await ctx.prepareRequest()
    if (prep !== 'ok') return needsSecrets()
    if (ctx.workspaces.latest()?.workspaces.some((row) => row.id === workspaceId)) {
      return fail('invalid_input', 'workspaceId is still a workspace.')
    }
    const rows = ctx.rows()
    const targetIds = new Set<string>()
    for (const row of rows) {
      // Only the ones the Snapshot counted: a kept one was decided on before.
      if (row.state === 'saved' && !row.kept && row.workspace?.id === workspaceId) {
        targetIds.add(row.id)
      }
    }
    if (targetIds.size === 0) {
      ctx.refreshView()
      return done(null)
    }
    if (op === 'keep') {
      const nextRows: IndexRow[] = rows.map((row) =>
        row.state === 'saved' && targetIds.has(row.id) ? { ...row, kept: true } : row
      )
      if (ctx.isStopped()) return needsSecrets()
      try {
        await ctx.store.setIndex(serializeIndex({ v: 1, rows: nextRows }))
      } catch {
        ctx.setIndexKnown(false)
        ctx.scheduleCleanup()
        return needsSecrets()
      }
      if (!ctx.isStopped()) {
        ctx.setRows(nextRows)
        ctx.setIndexKnown(true)
        ctx.refreshView()
        ctx.clearCleanupIfDone()
      }
      return done(null)
    }
    const markedRows: IndexRow[] = rows.map((row) =>
      row.state === 'saved' && targetIds.has(row.id)
        ? { state: 'deleting', id: row.id }
        : row
    )
    if (ctx.isStopped()) return needsSecrets()
    try {
      await ctx.store.setIndex(serializeIndex({ v: 1, rows: markedRows }))
    } catch {
      ctx.setIndexKnown(false)
      ctx.scheduleCleanup()
      return needsSecrets()
    }
    if (ctx.isStopped()) return done(null)
    ctx.setRows(markedRows)
    ctx.setIndexKnown(true)
    ctx.refreshView()
    const finished = await finishUnfinishedRows({
      store: ctx.store,
      isStopped: () => ctx.isStopped(),
      rows: markedRows,
      deletingIds: targetIds
    })
    if (finished.ok) {
      if (!ctx.isStopped()) {
        ctx.setRows(finished.rows)
        ctx.setIndexKnown(true)
      }
    } else if (finished.indexLost) {
      ctx.setIndexKnown(false)
    }
    if (ctx.isStopped()) return done(null)
    if (ctx.needsCleanup()) ctx.scheduleCleanup()
    else ctx.clearCleanupIfDone()
    return done(null)
  })
}
