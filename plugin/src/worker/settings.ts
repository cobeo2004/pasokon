// The worker's settings: idleSuspendMinutes from 1 to 1440 and mcpMode codemode or direct.

import type { OrcaWorkerApi } from 'orca/worker'

export const IDLE_KEY = 'idleSuspendMinutes'
export const MCP_KEY = 'mcpMode'
export const DEFAULT_IDLE_MINUTES = 30
/** The daemon refuses to start with more. */
export const MAX_IDLE_MINUTES = 1440
export const MCP_MODES = ['codemode', 'direct'] as const
export type McpMode = (typeof MCP_MODES)[number]
export const DEFAULT_MCP_MODE: McpMode = 'codemode'

export type WorkerSettings = {
  idleSuspendMinutes: number
  mcpMode: McpMode
}

export const DEFAULT_SETTINGS: WorkerSettings = {
  idleSuspendMinutes: DEFAULT_IDLE_MINUTES,
  mcpMode: DEFAULT_MCP_MODE
}

export type PendingSettings = {
  changed(ready: boolean, settings: WorkerSettings): void
  ready(): void
}

/** Holds the newest settings while the daemon is away, and sends them when it is ready. */
export function createPendingSettings(send: (settings: WorkerSettings) => void): PendingSettings {
  let pending: WorkerSettings | null = null
  return {
    changed(ready, settings) {
      if (!ready) {
        pending = settings
        return
      }
      send(settings)
    },
    ready() {
      if (pending === null) return
      const settings = pending
      pending = null
      send(settings)
    }
  }
}

export function normalizeIdleMinutes(value: unknown): number {
  return typeof value === 'number' && Number.isInteger(value) && value >= 1
    ? Math.min(value, MAX_IDLE_MINUTES)
    : DEFAULT_IDLE_MINUTES
}

export function normalizeMcpMode(value: unknown): McpMode {
  return value === 'direct' ? 'direct' : DEFAULT_MCP_MODE
}

export async function readSettings(orca: OrcaWorkerApi): Promise<WorkerSettings> {
  let idle: unknown
  let mode: unknown
  try {
    idle = await orca.settings.get(IDLE_KEY)
  } catch {
    idle = undefined
  }
  try {
    mode = await orca.settings.get(MCP_KEY)
  } catch {
    mode = undefined
  }
  return {
    idleSuspendMinutes: normalizeIdleMinutes(idle),
    mcpMode: normalizeMcpMode(mode)
  }
}

export type SettingsWatcher = {
  settings(): WorkerSettings
  stop(): void
}

export function watchSettings(
  orca: OrcaWorkerApi,
  initial: WorkerSettings,
  onChanged: (settings: WorkerSettings) => void
): SettingsWatcher {
  let settings = { ...initial }
  const subscription = orca.settings.onDidChange(({ key }) => {
    if (key !== IDLE_KEY && key !== MCP_KEY) return
    void orca.settings
      .get(key)
      .then((value) => {
        const next = { ...settings }
        if (key === IDLE_KEY) next.idleSuspendMinutes = normalizeIdleMinutes(value)
        else next.mcpMode = normalizeMcpMode(value)
        if (
          next.idleSuspendMinutes === settings.idleSuspendMinutes &&
          next.mcpMode === settings.mcpMode
        ) {
          return
        }
        settings = next
        onChanged(next)
      })
      .catch(() => {})
  })
  return {
    settings: () => settings,
    stop: () => subscription.dispose()
  }
}
