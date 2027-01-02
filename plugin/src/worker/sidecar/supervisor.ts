// The daemon child across restarts: discovery, back-off, connection and stopping.
import { SIDECAR_NOT_STARTED_DETAIL, type SidecarState } from '../state/health.ts'
import { findSidecar } from './find.ts'
import { startProcess, type FirstLine, type ProcessRun } from './process.ts'
import {
  DAEMON_PROTOCOL, MISSING_RETRY_MS, READY_RESET_MS, RETRY_DELAYS_MS, WORKER_VERSION,
  type Connection, type Supervisor, type SupervisorOptions
} from './supervisor-types.ts'

export { DAEMON_PROTOCOL, MISSING_RETRY_MS, READY_RESET_MS, RETRY_DELAYS_MS, WORKER_VERSION } from './supervisor-types.ts'
export type { Connection, Supervisor, SupervisorOptions } from './supervisor-types.ts'

const sameSidecar = (a: SidecarState, b: SidecarState): boolean =>
  a.kind === b.kind && ('detail' in a ? a.detail : '') === ('detail' in b ? b.detail : '')

export function createSupervisor(options: SupervisorOptions): Supervisor {
  const { deps } = options
  let started = false, stopped = false
  let stopPromise: Promise<void> | null = null
  let runCounter = 0, activeRun = 0
  let active: ProcessRun | null = null
  let activeReady = false, handled = false
  let connection: Connection | null = null
  let sidecar: SidecarState = { kind: 'checking' }
  let failures = 0, wrongStopped = false
  let cancelRetry: (() => void) | null = null
  let cancelReadyReset: (() => void) | null = null
  let waiters: (() => void)[] = []
  let restarting = false, restartPromise: Promise<void> | null = null
  let notedPath: string | null = null, notedIdentity: string | null = null

  const noteOutcome = (): void => {
    const all = waiters
    waiters = []
    for (const wake of all) wake()
  }

  const setSidecar = (next: SidecarState): void => {
    if (sameSidecar(sidecar, next)) return
    sidecar = next
    options.onSidecar?.(next)
  }

  const clearRetry = (): void => { cancelRetry?.(); cancelRetry = null }
  const clearReadyReset = (): void => { cancelReadyReset?.(); cancelReadyReset = null }

  const retryDelay = (): number => RETRY_DELAYS_MS[Math.min(Math.max(failures - 1, 0), RETRY_DELAYS_MS.length - 1)]!

  const scheduleRetry = (ms: number): void => {
    clearRetry()
    if (stopped || restarting) return
    cancelRetry = deps.clock.setTimer(() => { cancelRetry = null; startAttempt(false) }, ms)
  }

  const failedBeforeReady = (proc: ProcessRun): void => {
    if (active !== proc) return
    active = null; activeRun = 0
    connection = null
    clearReadyReset()
    setSidecar({ kind: 'failed', detail: SIDECAR_NOT_STARTED_DETAIL })
    failures += 1; scheduleRetry(retryDelay()); noteOutcome()
    void proc.stop()
  }

  function startAttempt(manual: boolean): void {
    if (stopped || active || connection || restarting) return
    if (wrongStopped && !manual) return
    if (manual) wrongStopped = false
    clearRetry()
    const path = findSidecar(deps)
    if (!path) {
      setSidecar({ kind: 'missing' }); scheduleRetry(MISSING_RETRY_MS); noteOutcome()
      return
    }
    notedPath = path; notedIdentity = deps.files.identity(path)
    runCounter += 1
    const run = runCounter
    activeRun = run
    activeReady = false
    handled = false
    let proc: ProcessRun
    const current = (): boolean => !stopped && active === proc && activeRun === run && !handled
    try {
      proc = startProcess({
        path,
        settings: options.getSettings(),
        deps,
        log: options.log,
        onFirstLine: (line: FirstLine) => {
          if (!current()) return
          if (!line.ready) {
            handled = true
            const detail = typeof line.message === 'string' && line.message.length > 0 ? line.message : 'The pasokon service could not start.'
            active = null; activeRun = 0
            connection = null
            clearReadyReset()
            setSidecar({ kind: 'failed', detail })
            failures += 1; scheduleRetry(retryDelay()); noteOutcome()
            void proc.stop()
            return
          }
          const protocolOk = line.protocol === DAEMON_PROTOCOL
          const versionOk = line.version === WORKER_VERSION
          if (!protocolOk || !versionOk) {
            handled = true
            wrongStopped = true
            active = null; activeRun = 0
            connection = null
            clearReadyReset()
            setSidecar({ kind: 'wrong', detail: `The pasokon service is the wrong version. This plugin needs version ${WORKER_VERSION}.` })
            noteOutcome()
            void proc.stop()
            return
          }
          if (typeof line.port !== 'number' || !Number.isInteger(line.port) || line.port <= 0 ||
            line.port > 65_535 || typeof line.operatorToken !== 'string' || line.operatorToken.length === 0) {
            failedBeforeReady(proc)
            return
          }
          const ready: Connection = { run, port: line.port, token: line.operatorToken }
          connection = ready
          activeReady = true
          clearReadyReset()
          cancelReadyReset = deps.clock.setTimer(() => {
            cancelReadyReset = null
            if (!stopped && connection?.run === run && active === proc) failures = 0
          }, READY_RESET_MS)
          noteOutcome()
          options.onReady?.(ready)
          setSidecar({ kind: 'ok' })
        },
        onFailure: () => failedBeforeReady(proc),
        onExit: () => {
          if (!current()) return
          handled = true
          const wasReady = activeReady && connection?.run === run
          active = null; activeRun = 0
          connection = null
          clearReadyReset()
          if (wasReady) {
            setSidecar({ kind: 'failed', detail: 'The pasokon service stopped.' })
            failures += 1; noteOutcome()
            options.onLost?.()
            scheduleRetry(retryDelay())
          } else {
            setSidecar({ kind: 'failed', detail: SIDECAR_NOT_STARTED_DETAIL })
            failures += 1; scheduleRetry(retryDelay()); noteOutcome()
          }
        }
      })
    } catch {
      active = null; activeRun = 0
      setSidecar({ kind: 'failed', detail: SIDECAR_NOT_STARTED_DETAIL })
      failures += 1; scheduleRetry(retryDelay()); noteOutcome()
      return
    }
    active = proc
  }

  return {
    start() {
      if (started || stopped || restarting) return
      started = true
      startAttempt(false)
    },
    recheck() {
      if (stopped || connection) return Promise.resolve()
      wrongStopped = false
      clearRetry()
      let settled = false
      const wait = new Promise<void>((resolve) =>
        waiters.push(() => {
          settled = true
          resolve()
        })
      )
      if (!restarting && !active) startAttempt(true)
      return settled ? Promise.resolve() : wait
    },
    restart() {
      if (restartPromise) return restartPromise
      if (stopped || !connection || !activeReady || !active) return Promise.resolve()
      restarting = true
      const proc = active
      const promise = (async () => {
        connection = null; activeReady = false
        options.onLost?.()
        setSidecar({ kind: 'checking' })
        clearReadyReset(); clearRetry(); handled = true
        await proc.stop()
        if (stopped) {
          restarting = false; restartPromise = null
          return
        }
        if (active === proc) { active = null; activeRun = 0 }
        restarting = false; restartPromise = null
        startAttempt(true)
      })()
      restartPromise = promise
      return promise
    },
    stop() {
      if (stopPromise) return stopPromise
      stopped = true
      clearRetry()
      clearReadyReset()
      const proc = active
      active = null; activeRun = 0
      connection = null
      noteOutcome()
      stopPromise = proc ? proc.stop() : Promise.resolve()
      return stopPromise
    },
    connection: () => connection,
    sidecar: () => sidecar,
    updated() {
      if (stopped || restarting || !connection || !activeReady) return false
      const path = findSidecar(deps)
      if (!path) return false
      const identity = deps.files.identity(path)
      if (!identity) return false
      return path !== notedPath || identity !== notedIdentity
    },
    program: () => notedPath
  }
}
