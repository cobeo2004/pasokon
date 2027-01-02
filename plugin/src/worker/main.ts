// activate/deactivate: builds the parts and wires them together, nothing else.

import type { OrcaWorkerApi } from 'orca/worker'
import type { HealthCheck, Snapshot } from '../protocol.ts'
import { createAttention } from './attention.ts'
import { createClient, TIMEOUTS, type Client } from './daemon/client.ts'
import { startWatch, type Watcher } from './daemon/watch.ts'
import { realDeps, type Deps } from './deps.ts'
import { registerLaunchHook } from './launch-hook.ts'
import { createPageKey } from './page-key.ts'
import { createPosts } from './posts.ts'
import { createRecheck, type Recheck } from './recheck.ts'
import { createTokenStore } from './remote/store.ts'
import { createRemoteTokens } from './remote/tokens.ts'
import { registerRequests } from './requests/register.ts'
import {
  createPendingSettings, DEFAULT_SETTINGS, readSettings, watchSettings,
  type SettingsWatcher, type WorkerSettings
} from './settings.ts'
import { checkPathCommand } from './sidecar/find.ts'
import { createSupervisor, type Connection, type Supervisor } from './sidecar/supervisor.ts'
import { createDoctor, type DoctorRunner } from './sidecar/doctor.ts'
import { createUpdateWatcher, type UpdateWatcher } from './sidecar/update.ts'
import { applyHealth, healthDeadline, healthOf, initialHealth, type HealthRecord, type SidecarState } from './state/health.ts'
import { mapSnapshot, type DaemonSnapshot } from './state/map.ts'
import { createPublisher } from './state/publisher.ts'
import { createViewerSlot, type ViewerSlot } from './viewer/slot.ts'
import { createVault, type VaultService } from './vault/vault.ts'
import { followWorkspaces, type Follow } from './workspaces/follow.ts'
import { createWorkspaces, type Workspaces } from './workspaces/list.ts'

type App = { start(): Promise<void>; deactivate(): Promise<void> }

function createApp(orca: OrcaWorkerApi, deps: Deps): App {
  const log = (line: string): void => orca.log(line)
  const attention = createAttention(orca)
  let stopped = false
  let health: HealthRecord = initialHealth(deps.clock.now())
  let spaces: Snapshot['spaces'] = [], orphans: Snapshot['orphans'] = [], running: Snapshot['running'] = { count: 0, max: 0 }
  let watcher: Watcher | null = null
  let supervisor!: Supervisor
  let client!: Client
  let viewerSlot!: ViewerSlot
  let follow!: Follow
  let recheck: Recheck | null = null
  let settingsWatch: SettingsWatcher | null = null
  let initialSettings: WorkerSettings = DEFAULT_SETTINGS
  let healthTimer: (() => void) | null = null
  let pathGen = 0
  let remoteTokens!: ReturnType<typeof createRemoteTokens>
  let update: UpdateWatcher | null = null, doctor: DoctorRunner | null = null
  let vault: VaultService

  const pageKey = createPageKey({ orca, clock: deps.clock })
  const posts = createPosts({ orca, clock: deps.clock })
  const pendingSettings = createPendingSettings(
    (settings) => void client.put('/settings', settings, TIMEOUTS.change)
  )
  const workspaces: Workspaces = createWorkspaces(orca, {
    onChange: () => render(),
    onList: () => vault.workspacesChanged()
  })
  vault = createVault({
    orca,
    clock: deps.clock,
    workspaces,
    onChange: () => render()
  })
  const publisher = createPublisher({
    deps, post: (snapshot) => posts.state(snapshot), mayPostNow: () => posts.mayPostNow(),
    initial: {
      health: healthOf(health),
      spaces: [],
      orphans: [],
      focused: null,
      running: { count: 0, max: 0 },
      vault: vault.snapshot()
    }
  })

  function scheduleHealthTimer(deadline: number | null): void {
    healthTimer?.(); healthTimer = null
    if (stopped || deadline === null) return
    const wait = Math.max(0, deadline - deps.clock.now())
    healthTimer = deps.clock.setTimer(() => {
      healthTimer = null
      if (stopped) return
      health = applyHealth(health, { type: 'tick' }, deps.clock.now()); render()
    }, wait)
  }

  function render(): void {
    if (stopped) return
    let deadline = healthDeadline(health)
    if (deadline !== null && deadline <= deps.clock.now()) {
      health = applyHealth(health, { type: 'tick' }, deps.clock.now())
      deadline = healthDeadline(health)
    }
    publisher.apply({
      health: healthOf(health),
      spaces,
      orphans,
      focused: workspaces.focused(),
      running,
      vault: vault.snapshot()
    })
    scheduleHealthTimer(deadline)
  }

  function stopWatch(): void {
    watcher?.stop(); watcher = null
  }

  function onSnapshot(_version: number, wire: DaemonSnapshot): void {
    if (stopped) return
    const hadDockerError = health.dockerError !== null
    let mapped
    try {
      mapped = mapSnapshot(wire, spaces)
    } catch {
      return
    }
    spaces = mapped.spaces; orphans = mapped.orphans; running = mapped.running
    remoteTokens.snapshot(wire)
    health = applyHealth(health, { type: 'snapshot', backendError: mapped.backendError }, deps.clock.now())
    if (hadDockerError && mapped.backendError === null) doctor?.wish()
    attention.update(spaces); render()
  }

  function startWatchNow(): void {
    stopWatch(); watcher = startWatch({ client, deps, onSnapshot })
  }

  function runPathCheck(): number {
    const gen = ++pathGen
    void checkPathCommand(deps).then((ok) => {
      if (stopped || gen !== pathGen) return
      health = applyHealth(health, { type: 'path', path: ok ? 'ok' : 'failed' }, deps.clock.now())
      render()
      recheck?.pathChecked(gen)
    })
    return gen
  }

  function onSidecar(state: SidecarState): void {
    if (stopped) return
    if (state.kind !== 'ok' && state.kind !== 'checking') viewerSlot.lost()
    health = applyHealth(health, { type: 'sidecar', sidecar: state }, deps.clock.now())
    render()
  }

  function onReady(connection: Connection): void {
    if (stopped) return
    health = applyHealth(health, { type: 'daemonReady', run: connection.run }, deps.clock.now())
    render()
    update?.ready()
    doctor?.wish()
    remoteTokens.ready()
    startWatchNow()
    follow.syncLast()
    pendingSettings.ready()
  }

  function onLost(): void {
    if (stopped) return
    viewerSlot.lost(); stopWatch()
    health = applyHealth(health, { type: 'daemonLost' }, deps.clock.now())
    render()
  }

  supervisor = createSupervisor({
    deps, getSettings: () => settingsWatch?.settings() ?? initialSettings, log, onSidecar, onReady, onLost
  })
  client = createClient({ deps, connection: () => supervisor.connection() })
  const tokenStore = createTokenStore(orca, deps.clock)
  remoteTokens = createRemoteTokens({ client, store: tokenStore })
  viewerSlot = createViewerSlot({
    deps, client, connection: () => supervisor.connection(), spaces: () => publisher.peek().spaces, posts
  })
  follow = followWorkspaces({ orca, deps, client, workspaces, onChange: () => render() })
  update = createUpdateWatcher({
    clock: deps.clock, updated: () => supervisor.updated(),
    onChange: (ready) => {
      if (stopped) return
      health = applyHealth(health, { type: 'update', ready }, deps.clock.now()); render()
    }
  })
  doctor = createDoctor({
    deps, program: () => supervisor.program(), currentRun: () => supervisor.connection()?.run ?? null,
    onResult: (result) => {
      if (stopped) return
      health = applyHealth(health, { type: 'doctor', doctor: result }, deps.clock.now()); render()
    }
  })
  recheck = createRecheck({
    client,
    supervisor,
    callbacks: {
      startPathCheck: runPathCheck,
      recheckStarted: () => {
        update?.check()
        doctor?.wish()
        health = applyHealth(health, { type: 'recheckStart' }, deps.clock.now())
        render()
      },
      recheckEnded: () => {
        health = applyHealth(health, { type: 'recheckEnd' }, deps.clock.now())
        render()
      },
      refreshAndSync: () => void follow.refreshAndSync(),
      currentWatcher: () => watcher,
      startWatch: startWatchNow
    }
  })

  return {
    async start() {
      void pageKey.start()
      const vaultStart = vault.start()
      await Promise.race([
        vaultStart,
        new Promise<void>((resolve) => setImmediate(resolve))
      ])
      registerRequests({
        orca, client, workspaces, publisher,
        files: deps.files, clipboard: deps.clipboard,
        recheckSetup: () => recheck?.start(),
        restartSidecar: () => supervisor.restart(),
        healthChecks: (): readonly HealthCheck[] => health.checks,
        log, viewerSlot, tokenStore, remoteTokens, pageKey, vault
      })
      registerLaunchHook(orca, { workspaces, spaces: () => spaces })
      initialSettings = await readSettings(orca)
      settingsWatch = watchSettings(orca, initialSettings, (settings) => {
        if (stopped) return
        pendingSettings.changed(client.ready(), settings)
      })
      runPathCheck()
      update?.start()
      await follow.refreshAndSync()
      follow.startTimer()
      supervisor.start()
    },
    async deactivate() {
      if (stopped) return
      stopped = true
      viewerSlot.deactivate()
      pageKey.stop()
      vault.stop()
      remoteTokens.stop()
      stopWatch()
      recheck?.stop()
      update?.stop()
      doctor?.stop()
      healthTimer?.()
      healthTimer = null
      follow.stop()
      settingsWatch?.stop()
      attention.stop()
      publisher.stop()
      await supervisor.stop()
    }
  }
}

let active: App | null = null

export default async function activate(orca: OrcaWorkerApi, deps: Deps = realDeps()): Promise<void> {
  const app = createApp(orca, deps)
  active = app
  await app.start()
}

export async function deactivate(): Promise<void> {
  const app = active
  active = null
  if (app) await app.deactivate()
}
