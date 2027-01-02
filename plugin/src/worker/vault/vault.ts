// The vault queue, list and request entry points, and the state for the Snapshot.

import type { OrcaWorkerApi } from 'orca/worker'
import type { Result, Vault } from '../../protocol.ts'
import type { Credential } from '../../vault-protocol.ts'
import { done, errorText, fail } from '../../ui/core/result.ts'
import type { Clock } from '../deps.ts'
import { NEEDS_SECRETS_MESSAGE } from '../requests/page-guard.ts'
import type { Workspaces } from '../workspaces/list.ts'
import { checkDraft } from './check-draft.ts'
import { finishUnfinishedRows, runDraftJobs } from './cleanup.ts'
import type { VaultContext } from './context.ts'
import { deleteCredential } from './delete.ts'
import type { IndexRow } from './index-format.ts'
import { leftOverRequest } from './left-over.ts'
import { ensureIndexLoaded as ensureIndexLoadedHost, loadVault, type LoadHost } from './load.ts'
import { createRetry, type RetryTimers } from './retry.ts'
import { saveCredential } from './save.ts'
import { createVaultStore } from './store.ts'
import { createVaultSnapshot } from './snapshot.ts'
import { credentialsList, type VaultState } from './view.ts'
import { syncWorkspaceNames } from './workspace-sync.ts'

export type VaultService = {
  start(): Promise<void>
  stop(): void
  snapshot(): Vault
  status(): VaultState
  workspacesChanged(): void
  list(): Promise<Result<{ credentials: Credential[] }>>
  save(input: {
    id: string | null
    draft: unknown
    secretsId: string | null
  }): Promise<Result<{ id: string }>>
  delete(id: string): Promise<Result>
  leftOver(workspaceId: string, op: 'keep' | 'delete'): Promise<Result>
}

export function createVault({
  orca,
  clock,
  workspaces,
  onChange
}: {
  orca: OrcaWorkerApi
  clock: Clock
  workspaces: Workspaces
  onChange: () => void
}): VaultService {
  const store = createVaultStore(orca, clock)
  const startedAt = clock.now()
  let mode: VaultState = 'starting'
  let permanent = false, stopped = false
  let rows: IndexRow[] = []
  let indexKnown = false
  const state = createVaultSnapshot({ clock, workspaces, onChange })
  /** Key -> draft id it must still hold, or null to empty it like the start does. */
  const draftJobs = new Map<string, string | null>()
  let queue: Promise<unknown> = Promise.resolve()
  let retry: RetryTimers, loadHost: LoadHost

  const serial = <T>(work: () => Promise<T>): Promise<T> => {
    const next = queue.then(work, work)
    queue = next.then(() => undefined, () => undefined)
    return next
  }

  const needsSecrets = <T = never>(): Result<T> =>
    fail<T>('not_supported', NEEDS_SECRETS_MESSAGE)

  const hasUnfinished = (): boolean =>
    rows.some((row) => row.state === 'deleting' || row.pending !== null)

  const needsCleanup = (): boolean => !indexKnown || hasUnfinished() || draftJobs.size > 0

  const refreshView = (): void => state.refresh(mode, rows, stopped)

  function ensureIndexLoaded(): Promise<'ok' | 'failed' | 'broken' | 'stopped'> {
    return ensureIndexLoadedHost(loadHost)
  }
  const scheduleCleanup = (): void => retry.scheduleCleanup(), clearCleanupIfDone = (): void => retry.clearCleanupIfDone()

  async function finishUnfinished(): Promise<boolean> {
    const result = await finishUnfinishedRows({
      store,
      isStopped: () => stopped,
      rows
    })
    if (result.ok) {
      if (!stopped) {
        rows = result.rows
        indexKnown = true
      }
      return !stopped
    }
    if (result.indexLost) indexKnown = false
    return false
  }

  async function runCleanup(): Promise<void> {
    if (stopped || mode !== 'ok') return
    if (!indexKnown) {
      const loaded = await ensureIndexLoaded()
      if (loaded === 'stopped' || loaded === 'broken') return
      if (loaded !== 'ok') {
        indexKnown = false
        scheduleCleanup()
        return
      }
    }
    if (hasUnfinished()) await finishUnfinished()
    if (!stopped && draftJobs.size > 0) {
      await runDraftJobs({ store, jobs: draftJobs, startedAt, isStopped: () => stopped })
    }
    if (stopped) return
    if (needsCleanup()) scheduleCleanup()
    else clearCleanupIfDone()
  }

  async function prepareRequest(): Promise<'ok' | 'failed' | 'broken' | 'stopped'> {
    if (mode !== 'ok') return 'broken'
    if (stopped) return 'stopped'
    if (!indexKnown) {
      const loaded = await ensureIndexLoaded()
      if (loaded !== 'ok') {
        if (loaded === 'failed') {
          indexKnown = false
          scheduleCleanup()
        }
        return loaded
      }
    }
    if (hasUnfinished()) {
      const finished = await finishUnfinished()
      if (!finished) {
        if (mode !== 'ok') return 'broken'
        if (stopped) return 'stopped'
        scheduleCleanup()
        return 'failed'
      }
    }
    if (!stopped) clearCleanupIfDone()
    return 'ok'
  }

  const ctx: VaultContext = {
    store,
    clock,
    workspaces,
    isStopped: () => stopped,
    mode: () => mode,
    setMode: (next) => { mode = next },
    rows: () => rows,
    setRows: (next) => { rows = next },
    indexKnown: () => indexKnown,
    setIndexKnown: (known) => { indexKnown = known },
    draftJobs,
    refreshView,
    ensureIndexLoaded,
    prepareRequest,
    scheduleCleanup,
    clearCleanupIfDone,
    needsCleanup,
    serial
  }

  loadHost = {
    store,
    draftJobs,
    isStopped: () => stopped,
    isOk: () => mode === 'ok',
    isPermanent: () => permanent,
    setMode: (next) => { mode = next },
    setPermanent: () => { permanent = true },
    rows: () => rows,
    setRows: (next) => { rows = next },
    indexKnown: () => indexKnown,
    setIndexKnown: (known) => { indexKnown = known },
    refreshView,
    finishUnfinished,
    syncWorkspaces: () => syncWorkspaceNames(ctx),
    needsCleanup,
    scheduleLoadRetry: () => retry.scheduleLoadRetry(),
    scheduleCleanup,
    loadSucceeded: () => retry.loadSucceeded(),
    cancelLoadTimer: () => retry.cancelLoadTimer(),
    cancelCleanupTimer: () => retry.cancelCleanupTimer()
  }
  retry = createRetry({
    clock,
    isStopped: () => stopped,
    isOk: () => mode === 'ok',
    isPermanent: () => permanent,
    needsCleanup,
    runLoad: () => { void serial(() => loadVault(loadHost)) },
    runCleanup: () => { void serial(runCleanup) }
  })

  function workspacesChanged(): void {
    if (stopped) return
    void serial(async () => {
      if (stopped || mode !== 'ok') return
      await syncWorkspaceNames(ctx)
    })
  }

  function list(): Promise<Result<{ credentials: Credential[] }>> {
    return serial(async () => {
      if (mode !== 'ok') {
        return mode === 'starting' ? fail('not_ready', errorText('not_ready')) : needsSecrets()
      }
      if (stopped) return needsSecrets()
      indexKnown = false
      const prep = await prepareRequest()
      if (prep !== 'ok') return needsSecrets()
      if (stopped) return needsSecrets()
      return done({ credentials: credentialsList(rows) })
    })
  }

  function save(input: {
    id: string | null
    draft: unknown
    secretsId: string | null
  }): Promise<Result<{ id: string }>> {
    const checked = checkDraft(input.draft)
    if (!checked.ok) return Promise.resolve({ ok: false, error: checked.error })
    if (input.id === null && input.secretsId === null) {
      return Promise.resolve(fail('invalid_input', 'secretsId is needed for a new credential.'))
    }
    return serial(() => saveCredential(ctx, input.id, checked.draft, input.secretsId))
  }

  function stop(): void {
    stopped = true
    retry.stop()
  }

  return {
    start: () => serial(() => loadVault(loadHost)),
    stop,
    snapshot: () => state.snapshot(mode),
    status: () => mode,
    workspacesChanged,
    list,
    save,
    delete: (id) => serial(() => deleteCredential(ctx, id)),
    leftOver: (workspaceId, op) => leftOverRequest(ctx, workspaceId, op)
  }
}
