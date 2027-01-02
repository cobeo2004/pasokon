// The worker's settings: idleSuspendMinutes, mcpMode, and the two project copy limits.

import type { OrcaWorkerApi } from 'orca/worker'

export const IDLE_KEY = 'idleSuspendMinutes'
export const MCP_KEY = 'mcpMode'
export const SYNC_MAX_MEGABYTES_KEY = 'syncMaxMegabytes'
export const SYNC_MAX_FILES_KEY = 'syncMaxFiles'
export const DEFAULT_IDLE_MINUTES = 30
/** The daemon refuses to start with more. */
export const MAX_IDLE_MINUTES = 1440
export const MCP_MODES = ['codemode', 'direct'] as const
export type McpMode = (typeof MCP_MODES)[number]
export const DEFAULT_MCP_MODE: McpMode = 'codemode'
export const DEFAULT_SYNC_MAX_MEGABYTES = 100
export const MAX_SYNC_MAX_MEGABYTES = 1024
export const DEFAULT_SYNC_MAX_FILES = 5000
export const MAX_SYNC_MAX_FILES = 50000
export const BYTES_PER_MEGABYTE = 1_048_576

const SETTING_KEYS = [IDLE_KEY, MCP_KEY, SYNC_MAX_MEGABYTES_KEY, SYNC_MAX_FILES_KEY] as const

export type WorkerSettings = {
  idleSuspendMinutes: number
  mcpMode: McpMode
  syncMaxMegabytes: number
  syncMaxFiles: number
}

export const DEFAULT_SETTINGS: WorkerSettings = {
  idleSuspendMinutes: DEFAULT_IDLE_MINUTES,
  mcpMode: DEFAULT_MCP_MODE,
  syncMaxMegabytes: DEFAULT_SYNC_MAX_MEGABYTES,
  syncMaxFiles: DEFAULT_SYNC_MAX_FILES
}

/** The settings object the daemon takes in its first line and in `PUT /settings`. */
export type SettingsBody = {
  idleSuspendMinutes: number
  mcpMode: McpMode
  syncMaxBytes: number
  syncMaxFiles: number
}

export function settingsBody(settings: WorkerSettings): SettingsBody {
  return {
    idleSuspendMinutes: settings.idleSuspendMinutes,
    mcpMode: settings.mcpMode,
    syncMaxBytes: settings.syncMaxMegabytes * BYTES_PER_MEGABYTE,
    syncMaxFiles: settings.syncMaxFiles
  }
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

function normalizeWhole(value: unknown, fallback: number, top: number): number {
  return typeof value === 'number' && Number.isInteger(value) && value >= 1
    ? Math.min(value, top)
    : fallback
}

export function normalizeIdleMinutes(value: unknown): number {
  return normalizeWhole(value, DEFAULT_IDLE_MINUTES, MAX_IDLE_MINUTES)
}

export function normalizeSyncMegabytes(value: unknown): number {
  return normalizeWhole(value, DEFAULT_SYNC_MAX_MEGABYTES, MAX_SYNC_MAX_MEGABYTES)
}

export function normalizeSyncFiles(value: unknown): number {
  return normalizeWhole(value, DEFAULT_SYNC_MAX_FILES, MAX_SYNC_MAX_FILES)
}

export function normalizeMcpMode(value: unknown): McpMode {
  return value === 'direct' ? 'direct' : DEFAULT_MCP_MODE
}

export async function readSettings(orca: OrcaWorkerApi): Promise<WorkerSettings> {
  const read = async (key: string): Promise<unknown> => {
    try {
      return await orca.settings.get(key)
    } catch {
      return undefined
    }
  }
  return {
    idleSuspendMinutes: normalizeIdleMinutes(await read(IDLE_KEY)),
    mcpMode: normalizeMcpMode(await read(MCP_KEY)),
    syncMaxMegabytes: normalizeSyncMegabytes(await read(SYNC_MAX_MEGABYTES_KEY)),
    syncMaxFiles: normalizeSyncFiles(await read(SYNC_MAX_FILES_KEY))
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
    if (!(SETTING_KEYS as readonly string[]).includes(key)) return
    void orca.settings
      .get(key)
      .then((value) => {
        const next = { ...settings }
        if (key === IDLE_KEY) next.idleSuspendMinutes = normalizeIdleMinutes(value)
        else if (key === MCP_KEY) next.mcpMode = normalizeMcpMode(value)
        else if (key === SYNC_MAX_MEGABYTES_KEY) next.syncMaxMegabytes = normalizeSyncMegabytes(value)
        else next.syncMaxFiles = normalizeSyncFiles(value)
        if (
          next.idleSuspendMinutes === settings.idleSuspendMinutes &&
          next.mcpMode === settings.mcpMode &&
          next.syncMaxMegabytes === settings.syncMaxMegabytes &&
          next.syncMaxFiles === settings.syncMaxFiles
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
