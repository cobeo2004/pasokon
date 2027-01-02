// One credential delete: mark it deleting, remove its secret, then remove its row.

import type { Result } from '../../protocol.ts'
import { done, errorText, fail } from '../../ui/core/result.ts'
import { NEEDS_SECRETS_MESSAGE } from '../requests/page-guard.ts'
import { finishUnfinishedRows } from './cleanup.ts'
import type { VaultContext } from './context.ts'
import { serializeIndex, type IndexRow } from './index-format.ts'

const needsSecrets = <T = never>(): Result<T> =>
  fail<T>('not_supported', NEEDS_SECRETS_MESSAGE)

export async function deleteCredential(ctx: VaultContext, id: string): Promise<Result> {
  if (ctx.mode() !== 'ok') {
    return ctx.mode() === 'starting'
      ? fail('not_ready', errorText('not_ready'))
      : needsSecrets()
  }
  const prep = await ctx.prepareRequest()
  if (prep !== 'ok') return needsSecrets()
  const rows = ctx.rows()
  const found = rows.find((row) => row.id === id)
  if (found === undefined || found.state !== 'saved') {
    return fail('credential_not_found', errorText('credential_not_found'))
  }
  const markedRows: IndexRow[] = rows.map((row) =>
    row.id === id ? { state: 'deleting', id } : row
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
    deletingIds: new Set([id])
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
}
