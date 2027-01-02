// Maps the daemon's Snapshot wire shape to the contract's Spaces and Orphans. Pure.

import type { Backend, Lease, Orphan, Space, SpaceOp, SpaceStatus } from '../../protocol.ts'
import { mapProject, type DaemonProject } from './project.ts'

type Guest = Space['guest']

export type DaemonProgress = { phase: string; fraction: number | null }

export type DaemonStatus =
  | { kind: 'running' }
  | { kind: 'suspended'; why: 'idle' | 'person' }
  | { kind: 'stopped' }
  | { kind: 'busy'; op: string; detail?: DaemonProgress | null }
  | { kind: 'failed'; message: string }

export type DaemonLease = Lease

export type DaemonSpace = {
  id: string
  name: string
  backend: Backend
  guest: Guest
  workspace: { id: string; name: string } | null
  removedWorkspace: string | null
  status: DaemonStatus
  lease: DaemonLease
  lastActiveAt: number
  memoryMb?: number
  project?: DaemonProject | null
  hostPort?: number | null
}

export type DaemonOrphan = {
  runtimeId: string
  name: string
  power: 'running' | 'paused' | 'stopped'
  createdAt: number | null
}

export type DaemonSnapshot = {
  spaces: DaemonSpace[]
  orphans: DaemonOrphan[]
  running: number
  maxRunning: number
  backendError: string | null
  stateSetAside?: boolean
}

export type MappedSnapshot = {
  spaces: Space[]
  orphans: Orphan[]
  running: { count: number; max: number }
  backendError: string | null
}

const PHASES: Record<string, string> = {
  preparing: 'Getting ready',
  pulling: 'Downloading the desktop',
  creating: 'Creating',
  booting: 'Starting the desktop',
  waiting_for_services: 'Almost ready',
  connecting: 'Almost ready',
  ready: 'Ready'
}

const CAN_DOCKER = { teleport: false, clipboard: true, externalViewer: true, reset: true, suspend: true }
const CAN_REMOTE = { teleport: false, clipboard: true, externalViewer: false, reset: false, suspend: false }

function mapDetail(detail: DaemonProgress | null | undefined): string | undefined {
  if (!detail || typeof detail.phase !== 'string') return undefined
  const label = PHASES[detail.phase]
  if (!label) return undefined
  const fraction = detail.fraction
  if (fraction === null || fraction === undefined || typeof fraction !== 'number' || !Number.isFinite(fraction)) {
    return label
  }
  const percent = Math.floor(Math.min(1, Math.max(0, fraction)) * 100)
  return `${label} ${percent}%`
}

function mapOp(op: string, previous: Space | undefined): SpaceOp {
  switch (op) {
    case 'create':
      return 'creating'
    case 'start':
      return previous?.status.kind === 'suspended' ||
        (previous?.status.kind === 'busy' && previous.status.op === 'resuming')
        ? 'resuming'
        : 'starting'
    case 'restart':
      return 'restarting'
    case 'pause':
      return 'suspending'
    case 'stop':
      return 'stopping'
    case 'reset':
      return 'resetting'
    case 'delete':
      return 'deleting'
    default:
      return 'starting'
  }
}

function mapStatus(status: DaemonStatus, previous: Space | undefined): SpaceStatus {
  switch (status.kind) {
    case 'running':
      return { kind: 'running' }
    case 'suspended':
      return { kind: 'suspended', why: status.why === 'person' ? 'person' : 'idle' }
    case 'stopped':
      return { kind: 'stopped' }
    case 'failed':
      return { kind: 'failed', message: status.message }
    case 'busy': {
      const op = mapOp(status.op, previous)
      const detail = mapDetail(status.detail)
      return detail === undefined ? { kind: 'busy', op } : { kind: 'busy', op, detail }
    }
  }
}

function mapLease(lease: DaemonLease): Lease {
  switch (lease.owner) {
    case 'agent':
      return {
        owner: 'agent',
        epoch: lease.epoch,
        agent: lease.agent ? { label: lease.agent.label, lastActionAt: lease.agent.lastActionAt } : null
      }
    case 'agent_requested_human':
      return {
        owner: 'agent_requested_human',
        epoch: lease.epoch,
        agent: { label: lease.agent.label },
        reason: lease.reason,
        requestedAt: lease.requestedAt,
        expiresAt: lease.expiresAt
      }
    case 'human':
      return {
        owner: 'human',
        epoch: lease.epoch,
        since: lease.since,
        request: lease.request
          ? {
              agentLabel: lease.request.agentLabel,
              reason: lease.request.reason,
              waiting: lease.request.waiting
            }
          : null
      }
  }
}

export function mapSnapshot(wire: DaemonSnapshot, previousSpaces: readonly Space[] = []): MappedSnapshot {
  const previous = new Map(previousSpaces.map((space) => [space.id, space]))
  const spaces: Space[] = wire.spaces.map((space) => ({
    id: space.id,
    name: space.name,
    backend: space.backend,
    guest: space.guest,
    workspace: space.workspace ? { id: space.workspace.id, name: space.workspace.name } : null,
    removedWorkspace: space.removedWorkspace ?? null,
    status: mapStatus(space.status, previous.get(space.id)),
    lease: mapLease(space.lease),
    lastActiveAt: space.lastActiveAt,
    can: { ...(space.backend === 'remote' ? CAN_REMOTE : CAN_DOCKER) },
    project: mapProject(space.project, space.hostPort)
  }))
  const orphans: Orphan[] = wire.orphans.map((orphan) => ({
    runtimeId: orphan.runtimeId,
    backend: 'docker',
    label: orphan.name,
    createdAt: typeof orphan.createdAt === 'number' ? orphan.createdAt : null,
    running: orphan.power === 'running',
    workspaceName: null
  }))
  return {
    spaces,
    orphans,
    running: { count: wire.running, max: wire.maxRunning },
    backendError: typeof wire.backendError === 'string' ? wire.backendError : null
  }
}
