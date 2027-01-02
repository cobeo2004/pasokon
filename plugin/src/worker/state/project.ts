// Maps the daemon's project part of a Space to the contract's Project. Pure.

import type { ErrorCode, Project } from '../../protocol.ts'

export type DaemonSynced = {
  workspace?: { id?: string; name?: string }
  at?: number
  files?: number
  bytes?: number
}

export type DaemonManifest = {
  kind?: string
  previewPort?: number | null
  start?: boolean
  details?: string[]
}

export type DaemonJob = {
  step?: string
  by?: string
  startedAt?: number
  done?: number | null
  total?: number | null
}

export type DaemonServer = {
  state?: string
  url?: string | null
}

export type DaemonFailure = {
  code?: string
  message?: string
  details?: string[]
  output?: boolean
}

export type DaemonProject = {
  synced?: DaemonSynced | null
  manifest?: DaemonManifest | null
  job?: DaemonJob | null
  ready?: boolean
  server?: DaemonServer | null
  failure?: DaemonFailure | null
}

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === 'object' && value !== null && !Array.isArray(value)

const text = (value: unknown): string => (typeof value === 'string' ? value : '')

const whole = (value: unknown): number | null =>
  typeof value === 'number' && Number.isFinite(value) && Number.isInteger(value) && value >= 0
    ? value
    : null

const wholeOrZero = (value: unknown): number => whole(value) ?? 0

const strings = (value: unknown): string[] =>
  Array.isArray(value) ? value.filter((item): item is string => typeof item === 'string') : []

const CODES: Record<ErrorCode, true> = {
  not_ready: true,
  space_not_found: true,
  space_not_running: true,
  space_busy: true,
  space_limit_reached: true,
  not_enough_memory: true,
  stale_lease: true,
  viewer_gone: true,
  viewer_elsewhere: true,
  no_local_workspace: true,
  not_supported: true,
  invalid_input: true,
  too_large: true,
  backend_failed: true,
  sync_too_large: true,
  sync_failed: true,
  setup_failed: true,
  server_failed: true,
  manifest_invalid: true,
  human_in_control: true,
  port_blocked: true,
  not_from_page: true,
  approval_ended: true,
  credential_not_found: true,
  credential_name_taken: true,
  credential_approval_denied: true,
  credential_approval_timeout: true,
  origin_mismatch: true,
  draft_gone: true
}

const KNOWN_CODES: ReadonlySet<string> = new Set<string>(Object.keys(CODES))

function mapSynced(wire: unknown): Project['synced'] {
  if (!isRecord(wire)) return null
  const workspace = isRecord(wire.workspace) ? wire.workspace : {}
  return {
    workspace: { id: text(workspace.id), name: text(workspace.name) },
    at: wholeOrZero(wire.at),
    files: wholeOrZero(wire.files),
    bytes: wholeOrZero(wire.bytes)
  }
}

function mapManifest(wire: unknown): Project['manifest'] {
  if (!isRecord(wire)) return null
  if (wire.kind === 'none') return { kind: 'none' }
  if (wire.kind === 'ok') {
    return { kind: 'ok', previewPort: whole(wire.previewPort), start: wire.start === true }
  }
  if (wire.kind === 'invalid') return { kind: 'invalid', details: strings(wire.details) }
  return null
}

function mapJob(wire: unknown): Project['job'] {
  if (!isRecord(wire)) return null
  const step = wire.step
  const known = step === 'checking' || step === 'copying' || step === 'setup' || step === 'starting'
  return {
    step: known ? step : 'checking',
    by: wire.by === 'agent' ? 'agent' : 'person',
    startedAt: wholeOrZero(wire.startedAt),
    done: whole(wire.done),
    total: whole(wire.total)
  }
}

function mapServer(wire: unknown): Project['server'] {
  if (!isRecord(wire)) return null
  return {
    state: wire.state === 'running' ? 'running' : 'exited',
    url: typeof wire.url === 'string' ? wire.url : null
  }
}

function mapFailure(wire: unknown): Project['failure'] {
  if (!isRecord(wire)) return null
  const code =
    typeof wire.code === 'string' && KNOWN_CODES.has(wire.code)
      ? (wire.code as ErrorCode)
      : 'backend_failed'
  return {
    code,
    message: text(wire.message),
    details: strings(wire.details),
    output: wire.output === true
  }
}

/** Maps the service's project object and hostPort, or null when the service sent no project. */
export function mapProject(
  wire: DaemonProject | null | undefined,
  hostPort: number | null | undefined
): Project | null {
  if (!isRecord(wire)) return null
  return {
    synced: mapSynced(wire.synced),
    manifest: mapManifest(wire.manifest),
    job: mapJob(wire.job),
    ready: wire.ready === true,
    server: mapServer(wire.server),
    failure: mapFailure(wire.failure),
    port: whole(hostPort)
  }
}
