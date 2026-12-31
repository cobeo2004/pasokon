// setup.recheck: a sidecar attempt, a list, a PATH check and a forced snapshot, finished when all
// four have answered. The request itself answers at once.

import type { Client } from './daemon/client.ts'
import type { Watcher } from './daemon/watch.ts'
import type { Supervisor } from './sidecar/supervisor.ts'

type Check = {
  pathDone: boolean
  sidecarDone: boolean
  snapshotDone: boolean
  pathGen: number
  forced: boolean
}

export type RecheckCallbacks = {
  startPathCheck(): number
  recheckStarted(): void
  recheckEnded(): void
  refreshAndSync(): void
  currentWatcher(): Watcher | null
  startWatch(): void
}

export type Recheck = {
  start(): void
  pathChecked(gen: number): void
  stop(): void
}

export function createRecheck({
  client,
  supervisor,
  callbacks
}: {
  client: Client
  supervisor: Supervisor
  callbacks: RecheckCallbacks
}): Recheck {
  let active: Check | null = null
  let stopped = false

  function maybeFinish(): void {
    const check = active
    if (stopped || !check || !check.pathDone || !check.sidecarDone || !check.snapshotDone) return
    active = null
    callbacks.recheckEnded()
  }

  function startForce(check: Check): void {
    if (check.forced || !client.ready()) return
    check.forced = true
    if (!callbacks.currentWatcher()) callbacks.startWatch()
    const watcher = callbacks.currentWatcher()
    const done = (): void => {
      if (active !== check) return
      check.snapshotDone = true
      maybeFinish()
    }
    if (watcher) void watcher.force().then(done, done)
    else done()
  }

  return {
    start() {
      if (stopped) return
      const check: Check = {
        pathDone: false,
        sidecarDone: false,
        snapshotDone: false,
        pathGen: -1,
        forced: false
      }
      active = check
      callbacks.recheckStarted()
      check.pathGen = callbacks.startPathCheck()
      callbacks.refreshAndSync()
      void supervisor.recheck().then(() => {
        if (active !== check) return
        check.sidecarDone = true
        if (!client.ready()) check.snapshotDone = true
        else startForce(check)
        maybeFinish()
      })
      if (client.ready()) startForce(check)
    },
    pathChecked(gen) {
      if (!active || active.pathGen !== gen) return
      active.pathDone = true
      maybeFinish()
    },
    stop() {
      stopped = true
      active = null
    }
  }
}
