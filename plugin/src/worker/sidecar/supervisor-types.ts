// Shared constants and types for the daemon supervisor.

import type { Deps } from '../deps.ts'
import type { WorkerSettings } from '../settings.ts'
import type { SidecarState } from '../state/health.ts'

export const WORKER_VERSION = '0.1.0'
export const DAEMON_PROTOCOL = 1
export const READY_RESET_MS = 60_000
export const MISSING_RETRY_MS = 30_000
export const RETRY_DELAYS_MS = [1_000, 2_000, 5_000, 10_000, 30_000]

export type Connection = { run: number; port: number; token: string }

export type SupervisorOptions = {
  deps: Deps
  getSettings: () => WorkerSettings
  log: (line: string) => void
  onSidecar?: (state: SidecarState) => void
  onReady?: (connection: Connection) => void
  onLost?: () => void
}

export type Supervisor = {
  start(): void
  recheck(): Promise<void>
  restart(): Promise<void>
  stop(): Promise<void>
  connection(): Connection | null
  sidecar(): SidecarState
  updated(): boolean
  program(): string | null
}
