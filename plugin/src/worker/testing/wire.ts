// Builders for the daemon's wire Snapshot and the contract Snapshot in tests.

import type { Lease, Orphan, Space, SpaceStatus } from '../../protocol.ts'
import type { DaemonLease, DaemonOrphan, DaemonSnapshot, DaemonSpace, DaemonStatus } from '../state/map.ts'
import type { DaemonProject } from '../state/project.ts'
import type { PublisherParts } from '../state/publisher.ts'

export const NOW = 1_000_000_000

export const agentLease = (over: Partial<Extract<Lease, { owner: 'agent' }>> = {}): DaemonLease => ({
  owner: 'agent',
  epoch: 1,
  agent: null,
  ...over
})

export const askingLease = (
  over: Partial<Extract<Lease, { owner: 'agent_requested_human' }>> = {}
): DaemonLease => ({
  owner: 'agent_requested_human',
  epoch: 2,
  agent: { label: 'Claude' },
  reason: 'Sign in',
  requestedAt: NOW,
  expiresAt: NOW + 900_000,
  ...over
})

export const humanLease = (over: Partial<Extract<Lease, { owner: 'human' }>> = {}): DaemonLease => ({
  owner: 'human',
  epoch: 2,
  since: NOW,
  request: null,
  ...over
})

export function daemonSpace(id: string, over: Partial<DaemonSpace> = {}): DaemonSpace {
  return {
    id,
    name: id,
    backend: 'docker',
    guest: 'linux',
    workspace: null,
    removedWorkspace: null,
    status: { kind: 'running' },
    lease: agentLease(),
    lastActiveAt: NOW,
    memoryMb: 512,
    ...over
  }
}

export function remoteSpace(id: string, over: Partial<DaemonSpace> = {}): DaemonSpace {
  return daemonSpace(id, { backend: 'remote', memoryMb: 0, ...over })
}

export function daemonOrphan(runtimeId: string, over: Partial<DaemonOrphan> = {}): DaemonOrphan {
  return {
    runtimeId,
    name: `left-${runtimeId}`,
    power: 'running',
    createdAt: NOW - 1000,
    ...over
  }
}

export function daemonSnapshot(over: Partial<DaemonSnapshot> = {}): DaemonSnapshot {
  return {
    spaces: [],
    orphans: [],
    running: 0,
    maxRunning: 3,
    backendError: null,
    stateSetAside: false,
    ...over
  }
}

export function daemonProject(over: Partial<DaemonProject> = {}): DaemonProject {
  return {
    synced: null,
    manifest: null,
    job: null,
    ready: false,
    server: null,
    failure: null,
    ...over
  }
}

export function contractSpace(id: string, over: Partial<Space> = {}): Space {
  return {
    id,
    name: id,
    backend: 'docker',
    guest: 'linux',
    workspace: null,
    removedWorkspace: null,
    status: { kind: 'running' },
    lease: { owner: 'agent', epoch: 1, agent: null },
    lastActiveAt: NOW,
    can: { teleport: false, clipboard: false, externalViewer: true, reset: true, suspend: true },
    project: null,
    ...over
  }
}

export function contractOrphan(runtimeId: string, over: Partial<Orphan> = {}): Orphan {
  return {
    runtimeId,
    backend: 'docker',
    label: runtimeId,
    createdAt: null,
    running: true,
    workspaceName: null,
    ...over
  }
}

export function parts(over: Partial<PublisherParts> = {}): PublisherParts {
  return {
    health: { state: 'ok', checks: [] },
    spaces: [],
    orphans: [],
    focused: null,
    running: { count: 0, max: 3 },
    vault: { state: 'ok', rev: 0, approvals: [], grants: 0, leftOver: [] },
    ...over
  }
}

export function status(value: SpaceStatus): DaemonStatus {
  if (value.kind !== 'busy') return value as DaemonStatus
  return { kind: 'busy', op: 'create', detail: null }
}
