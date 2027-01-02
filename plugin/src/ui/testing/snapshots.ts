import type { Approval, Lease, Project, Snapshot, Space, Vault } from '../../protocol.ts'

export function space(id: string, over: Partial<Space> = {}): Space {
  return {
    id,
    name: id,
    backend: 'docker',
    guest: 'linux',
    workspace: null,
    removedWorkspace: null,
    status: { kind: 'running' },
    lease: agentLease(),
    lastActiveAt: 0,
    can: { teleport: false, clipboard: true, externalViewer: true, reset: true, suspend: true },
    project: null,
    ...over
  }
}

/** A remote computer, with what the worker says it can do. */
export function remoteSpace(id: string, over: Partial<Space> = {}): Space {
  const can = { teleport: false, clipboard: true, externalViewer: false, reset: false, suspend: false }
  return space(id, { backend: 'remote', can, ...over })
}

/** A computer's project side with nothing synced, running or failed. */
export function project(over: Partial<Project> = {}): Project {
  return { synced: null, manifest: null, job: null, ready: false, server: null, failure: null, port: null, ...over }
}

export function agentLease(epoch = 1): Lease {
  return { owner: 'agent', epoch, agent: null }
}

export function humanLease(epoch = 2): Lease {
  return { owner: 'human', epoch, since: 0, request: null }
}

export function askingLease(epoch = 2): Lease {
  return {
    owner: 'agent_requested_human',
    epoch,
    agent: { label: 'Claude' },
    reason: 'Sign in',
    requestedAt: 0,
    expiresAt: 900_000
  }
}

export function snapshot(rev: number, over: Partial<Snapshot> = {}): Snapshot {
  return {
    protocol: 1,
    rev,
    health: { state: 'ok', checks: [] },
    spaces: [],
    orphans: [],
    focused: null,
    running: { count: 0, max: 3 },
    vault: null,
    ...over
  }
}

/** A question for the login `Staging login` on the computer `app`, which waits until 900 000. */
export function approval(over: Partial<Approval> = {}): Approval {
  return {
    id: 'a1',
    spaceId: 'app',
    agentLabel: 'Claude',
    credential: { id: 'c1', name: 'Staging login', kind: 'login' },
    target: { kind: 'origin', text: 'https://staging.example.com' },
    askedAt: 1_000,
    expiresAt: 900_000,
    ...over
  }
}

export function vault(over: Partial<Vault> = {}): Vault {
  return { state: 'ok', rev: 1, approvals: [], grants: 0, leftOver: [], ...over }
}
