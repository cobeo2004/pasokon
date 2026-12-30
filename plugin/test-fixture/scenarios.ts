// One Snapshot per state the UI has to draw: the shots in ui-plan section 9, then each
// SpaceStatus and Lease shape. Timestamps are fixed, so a shot looks the same every time.

import type { HealthCheck, Lease, Orphan, Snapshot, Space, SpaceStatus } from '../src/protocol.ts'

export const NOW = 1_798_624_800_000 // 30 Dec 2026, 10:00 UTC
const MINUTE = 60_000

const APP = { id: 'ws-app', name: 'app' }
const DOCS = { id: 'ws-docs', name: 'docs' }
const REASON = 'Sign in to the staging site, then hand back.'

const agentNone: Lease = { owner: 'agent', epoch: 1, agent: null }
const agentActive: Lease = { owner: 'agent', epoch: 1, agent: { label: 'Claude', lastActionAt: NOW - 2000 } }
const asks: Lease = {
  owner: 'agent_requested_human',
  epoch: 2,
  agent: { label: 'Claude' },
  reason: REASON,
  requestedAt: NOW - MINUTE,
  expiresAt: NOW + 14 * MINUTE
}
const human: Lease = { owner: 'human', epoch: 3, since: NOW - MINUTE, request: null }
const humanAsked: Lease = {
  ...human,
  request: { agentLabel: 'Claude', reason: REASON, waiting: true }
}
const humanTimedOut: Lease = {
  ...human,
  request: { agentLabel: 'Claude', reason: REASON, waiting: false }
}

function space(over: Partial<Space> = {}): Space {
  return {
    id: 'app',
    name: 'app',
    backend: 'docker',
    guest: 'linux',
    workspace: APP,
    removedWorkspace: null,
    status: { kind: 'running' },
    lease: agentNone,
    lastActiveAt: NOW - MINUTE,
    can: { teleport: false, clipboard: true, externalViewer: true, reset: true, suspend: true },
    ...over
  }
}

const docs = space({ id: 'docs', name: 'docs', workspace: DOCS })
const bot = space({ id: 'bot', name: 'Research bot', workspace: null })

function check(id: HealthCheck['id'], title: string, over: Partial<HealthCheck> = {}): HealthCheck {
  return { id, title, status: 'ok', detail: '', fix: null, progress: null, ...over }
}

const healthy = [
  check('orca', 'Orca'),
  check('sidecar', 'pasokon sidecar'),
  check('path', 'pasokon on PATH'),
  check('docker', 'Docker'),
  check('memory', 'Memory'),
  check('image', 'Desktop image'),
  check('secrets', 'Secret storage')
]

const blocked = [
  check('orca', 'Orca'),
  check('sidecar', 'pasokon sidecar', {
    status: 'failed',
    detail: 'The sidecar is not installed.',
    fix: { kind: 'command', command: 'cargo install pasokon' }
  }),
  check('docker', 'Docker', { status: 'failed', detail: 'Docker is not running.' }),
  check('image', 'Desktop image', {
    status: 'failed',
    detail: 'The desktop image is not on this Mac yet.',
    fix: { kind: 'action', label: 'Download image' }
  }),
  check('lume', 'Lume', { status: 'optional_missing', detail: 'Needed only for macOS desktops.' })
]

function snapshot(spaces: Space[], over: Partial<Snapshot> = {}): Snapshot {
  return {
    protocol: 1,
    rev: 1,
    health: { state: 'ok', checks: healthy },
    spaces,
    orphans: [],
    focused: { ...APP, local: true },
    running: { count: spaces.filter((s) => s.status.kind === 'running' || s.status.kind === 'busy').length, max: 3 },
    ...over
  }
}

const withStatus = (status: SpaceStatus) => snapshot([space({ status })])
const withLease = (lease: Lease) => snapshot([space({ lease })])

const orphans: Orphan[] = [
  { runtimeId: 'r1', backend: 'docker', label: 'pasokon-old', createdAt: NOW - 90 * MINUTE, running: true, workspaceName: 'docs' },
  { runtimeId: 'r2', backend: 'docker', label: 'pasokon-scratch', createdAt: null, running: false, workspaceName: null }
]

export const SCENARIOS = {
  // the shots
  'blocked-setup': snapshot([], { health: { state: 'blocked', checks: blocked } }),
  empty: snapshot([]),
  'agent-working': snapshot([space({ lease: agentActive }), docs, bot]),
  'agent-asks': snapshot([space({ lease: asks }), docs]),
  'human-in-control': snapshot([space({ lease: human }), docs]),
  'hand-back-note': snapshot([space({ lease: humanAsked }), docs]),
  'limit-reached': snapshot([space({ status: { kind: 'stopped' } }), docs, bot, space({ id: 'extra', name: 'extra', workspace: null })]),
  orphans: snapshot([space()], { orphans }),
  'removed-workspace': snapshot([space(), space({ id: 'gone-ws', name: 'old-feature', workspace: null, removedWorkspace: 'old-feature' })]),
  'failed-space': snapshot([space({ status: { kind: 'failed', message: 'The desktop stopped unexpectedly.' } })]),
  suspended: withStatus({ kind: 'suspended', why: 'idle' }),
  /** A `.pasokon` file that names `app` finds no such Space here. */
  'unknown-space': snapshot([bot]),

  /** A name, an agent and a reason written as markup: all of it must show as text. */
  'markup-in-text': snapshot([
    space({
      name: '<i>app</i>',
      lease: { ...asks, agent: { label: '<b>Claude</b>' }, reason: '<img src=x onerror="window.injected=true">' }
    })
  ]),

  // each SpaceStatus
  'status-running': withStatus({ kind: 'running' }),
  'status-suspended-idle': withStatus({ kind: 'suspended', why: 'idle' }),
  'status-suspended-person': withStatus({ kind: 'suspended', why: 'person' }),
  'status-stopped': withStatus({ kind: 'stopped' }),
  'status-busy': withStatus({ kind: 'busy', op: 'starting', detail: 'Waiting for the desktop' }),
  'status-failed': withStatus({ kind: 'failed', message: 'The desktop stopped unexpectedly.' }),

  // each Lease shape
  'lease-agent-none': withLease(agentNone),
  'lease-agent-active': withLease(agentActive),
  'lease-asks': withLease(asks),
  'lease-human': withLease(human),
  'lease-human-asked': withLease(humanAsked),
  'lease-human-timed-out': withLease(humanTimedOut)
} satisfies Record<string, Snapshot>

export type ScenarioName = keyof typeof SCENARIOS
