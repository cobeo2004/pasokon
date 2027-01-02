// One credential save: checks against the index, then commits and finishes its unfinished steps.

import { randomBytes } from 'node:crypto'
import type { Result } from '../../protocol.ts'
import type { CredentialDraft, DraftFields, SecretFields, StoredDraft } from '../../vault-protocol.ts'
import {
  DRAFT_STALE_MS,
  NO_ROOM_MESSAGE,
  VAULT_LIMITS
} from '../../vault-protocol.ts'
import { done, errorText, fail } from '../../ui/core/result.ts'
import { NEEDS_SECRETS_MESSAGE } from '../requests/page-guard.ts'
import { finishUnfinishedRows } from './cleanup.ts'
import type { VaultContext } from './context.ts'
import { DRAFT_KEYS } from './store.ts'
import { INDEX_MAX_CHARS, serializeIndex, utf8ByteLength, type IndexRow, type SavedRow } from './index-format.ts'
import {
  mergeSecret, parseDraft, parseStoredSecret, secretFieldsBytes,
  storedSecretBytes, storedSecretText
} from './secret-fields.ts'
import { resolveWorkspace } from './workspace-sync.ts'

const needsSecrets = <T = never>(): Result<T> =>
  fail<T>('not_supported', NEEDS_SECRETS_MESSAGE)

export async function saveCredential(
  ctx: VaultContext,
  id: string | null,
  draft: CredentialDraft,
  secretsId: string | null
): Promise<Result<{ id: string }>> {
  if (ctx.mode() !== 'ok') {
    return ctx.mode() === 'starting'
      ? fail('not_ready', errorText('not_ready'))
      : needsSecrets()
  }
  const prep = await ctx.prepareRequest()
  if (prep !== 'ok') return needsSecrets()
  const rows = ctx.rows()
  let existing: SavedRow | null = null
  if (id !== null) {
    const found = rows.find((row) => row.id === id)
    if (found === undefined || found.state !== 'saved') {
      return fail('credential_not_found', errorText('credential_not_found'))
    }
    existing = found
    if (found.what.kind !== draft.what.kind) {
      return fail('invalid_input', 'what.kind cannot change after the first save.')
    }
  }
  const resolved = await resolveWorkspace(ctx, draft.workspaceId, existing)
  if (!resolved.ok) return fail(resolved.error.code, resolved.error.message)
  const workspace = resolved.workspace
  const lowerName = draft.name.toLowerCase()
  const ownId = existing?.id ?? null
  for (const row of rows) {
    if (row.state !== 'saved' || row.id === ownId) continue
    if (row.name.toLowerCase() !== lowerName) continue
    if (row.workspace === null || workspace === null || row.workspace.id === workspace.id) {
      return fail('credential_name_taken', errorText('credential_name_taken'))
    }
  }
  if (existing === null) {
    const savedRows = rows.filter((row) => row.state === 'saved').length
    if (savedRows >= VAULT_LIMITS.credentials) return fail('too_large', NO_ROOM_MESSAGE)
  }
  let draftFields: DraftFields | null = null
  let matchedKey: string | null = null
  const staleOthers: { key: string; id: string; at: number }[] = []
  if (secretsId !== null) {
    let texts: (string | null)[]
    try {
      texts = await Promise.all(DRAFT_KEYS.map((key) => ctx.store.getDraft(key)))
    } catch {
      return needsSecrets()
    }
    if (ctx.isStopped()) return needsSecrets()
    let matched: { key: string; draft: StoredDraft } | null = null
    for (let index = 0; index < DRAFT_KEYS.length; index++) {
      const parsed = parseDraft(texts[index])
      if (parsed === null) continue
      if (parsed.id === secretsId) {
        if (matched === null) matched = { key: DRAFT_KEYS[index]!, draft: parsed }
      } else {
        staleOthers.push({ key: DRAFT_KEYS[index]!, id: parsed.id, at: parsed.at })
      }
    }
    if (matched === null) return fail('draft_gone', errorText('draft_gone'))
    draftFields = matched.draft.fields
    matchedKey = matched.key
  }
  let savedFields: SecretFields | null = null
  let savedSecretText: string | null = null
  if (existing !== null) {
    let secretText: string | null
    try {
      secretText = await ctx.store.getSecret(existing.id)
    } catch {
      return needsSecrets()
    }
    if (ctx.isStopped()) return needsSecrets()
    savedSecretText = secretText
    savedFields = parseStoredSecret(secretText)
  }
  const merged = mergeSecret({
    kind: draft.what.kind,
    keys: draft.what.kind === 'env_bundle' ? draft.what.keys : [],
    draft: draftFields,
    saved: savedFields
  })
  if (!merged.ok) return fail(merged.error.code, merged.error.message)
  const fields = merged.fields
  const changed = merged.changed
  let what = draft.what
  if (what.kind === 'login' && fields.kind === 'login') {
    what = { ...what, totp: fields.totpSecret !== null }
  }
  if (secretFieldsBytes(fields) > VAULT_LIMITS.secretBytes) {
    return fail('too_large', errorText('too_large'))
  }
  const bytes = changed
    ? storedSecretBytes(fields)
    : savedSecretText !== null && existing !== null
      ? utf8ByteLength(savedSecretText)
      : existing!.bytes
  const newId = existing?.id ?? randomBytes(16).toString('hex')
  const workspaceChanged = existing !== null &&
    (existing.workspace?.id ?? null) !== (workspace?.id ?? null)
  const newRow: SavedRow = {
    state: 'saved',
    id: newId,
    version: existing ? existing.version + 1 : 1,
    bytes,
    name: draft.name,
    notes: draft.notes,
    policy: draft.policy,
    workspace: workspace ? { id: workspace.id, name: workspace.name } : null,
    what,
    lastUsed: existing?.lastUsed ?? null,
    kept: existing ? (workspaceChanged ? false : existing.kept) : false,
    pending: changed ? fields : null
  }
  const candidateRows: IndexRow[] = existing
    ? rows.map((row) => (row.id === existing!.id ? newRow : row))
    : [...rows, newRow]
  const indexText = serializeIndex({ v: 1, rows: candidateRows })
  const totalBytes = utf8ByteLength(indexText) +
    candidateRows.reduce((sum, row) => sum + (row.state === 'saved' ? row.bytes : 0), 0)
  if (indexText.length > INDEX_MAX_CHARS || totalBytes > VAULT_LIMITS.storeBytes) {
    return fail('too_large', NO_ROOM_MESSAGE)
  }
  if (ctx.isStopped()) return needsSecrets()
  try {
    await ctx.store.setIndex(indexText)
  } catch {
    ctx.setIndexKnown(false)
    ctx.scheduleCleanup()
    return needsSecrets()
  }
  ctx.setRows(candidateRows)
  ctx.setIndexKnown(true)
  ctx.refreshView()
  if (changed && !ctx.isStopped()) {
    const finished = await finishUnfinishedRows({
      store: ctx.store,
      isStopped: () => ctx.isStopped(),
      rows: candidateRows,
      deletingIds: new Set()
    })
    if (finished.ok) {
      if (!ctx.isStopped()) {
        ctx.setRows(finished.rows)
        ctx.setIndexKnown(true)
      }
    } else if (finished.indexLost) {
      ctx.setIndexKnown(false)
    }
  }
  if (!ctx.isStopped() && matchedKey !== null && secretsId !== null) {
    let current: string | null | undefined
    try {
      current = await ctx.store.getDraft(matchedKey)
    } catch {
      ctx.draftJobs.set(matchedKey, secretsId)
    }
    if (current !== undefined && !ctx.isStopped()) {
      const parsed = parseDraft(current)
      if (parsed !== null && parsed.id === secretsId) {
        try {
          await ctx.store.deleteDraft(matchedKey)
        } catch {
          ctx.draftJobs.set(matchedKey, secretsId)
        }
      }
    }
    for (const stale of staleOthers) {
      if (ctx.isStopped()) break
      if (ctx.clock.now() - stale.at > DRAFT_STALE_MS) {
        try {
          // Another page may have taken this key since it was read.
          const now = parseDraft(await ctx.store.getDraft(stale.key))
          if (ctx.isStopped()) break
          if (now?.id === stale.id) await ctx.store.deleteDraft(stale.key)
        } catch {
          ctx.draftJobs.set(stale.key, stale.id)
        }
      }
    }
  }
  if (ctx.isStopped()) return done({ id: newId })
  if (ctx.needsCleanup()) ctx.scheduleCleanup()
  else ctx.clearCleanupIfDone()
  return done({ id: newId })
}
