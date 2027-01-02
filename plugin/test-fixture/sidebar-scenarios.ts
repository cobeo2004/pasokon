// More Snapshots, for the sidebar's own parts: a download, things too long for 280 px, markup in
// left-over computers, a remote computer, a paused one with no room to start, and checks that fail
// while pasokon is ready.

import type { HealthCheck, Orphan, Snapshot, Space, SpaceStatus } from '../src/protocol.ts'
import { check, NOW, SCENARIOS, snapshot, space } from './scenarios.ts'

const MINUTE = 60_000
/** 60 characters, the most a name may have. */
const long = (n: number) => `Quarterly reconciliation and reporting scratch machine no. ${n}`
/** 200 characters. */
const COMMAND = 'cargo install --locked --git https://example.invalid/pasokon/pasokon.git pasokon && pasokon setup --sidecar /Users/someone/Library/ApplicationSupport/pasokon/bin/sidecar-with-a-very-long-name'
  .padEnd(200, '0')
  .slice(0, 200)

const image = (progress: number | null) =>
  check('image', 'Desktop image', {
    status: 'checking',
    detail: 'Downloading the desktop image.',
    fix: { kind: 'action', label: 'Download image' },
    progress
  })

const orphan = (runtimeId: string, label: string, over: Partial<Orphan> = {}): Orphan => ({
  runtimeId,
  backend: 'docker',
  label,
  createdAt: NOW - 90 * MINUTE,
  running: true,
  workspaceName: null,
  ...over
})

const at = (id: string, name: string, status: SpaceStatus, over: Partial<Space> = {}) =>
  space({ id, name, status, workspace: null, ...over })
const running: SpaceStatus = { kind: 'running' }
const paused: SpaceStatus = { kind: 'suspended', why: 'person' }
const asks = SCENARIOS['lease-asks'].spaces[0]!.lease

/** What a remote computer can do, as the worker says it. */
export const REMOTE_CAN: Space['can'] = { teleport: false, clipboard: true, externalViewer: false, reset: false, suspend: false }
/** One of Docker's, a remote `Build box` in this status, and a paused one. */
const withRemote = (status: SpaceStatus) =>
  snapshot([
    space(),
    at('far', 'Build box', status, { backend: 'remote', can: REMOTE_CAN }),
    at('bot', 'Research bot', paused)
  ])

const download = { kind: 'action', label: 'Download image' } as const
const onPath = check('path', 'pasokon on PATH', {
  status: 'failed',
  detail: 'Agents can’t run pasokon by name.',
  fix: { kind: 'command', command: 'ln -s ~/.pasokon/bin/pasokon /usr/local/bin/pasokon' }
})
/** pasokon is ready, and these of its checks are not. */
const ready = (...checks: HealthCheck[]) =>
  snapshot([space()], {
    health: {
      state: 'ok',
      checks: [
        check('docker', 'Docker'),
        ...checks,
        check('lume', 'lume', { status: 'optional_missing', detail: 'Only for macOS desktops.' })
      ]
    }
  })

export const SIDEBAR_SCENARIOS = {
  'needs-fixing': ready(
    onPath,
    check('image', 'Desktop image', { status: 'failed', detail: 'The download stopped.', fix: download })
  ),
  /** As `needs-fixing`, with the path put right and the image on its way. */
  fixing: ready(check('path', 'pasokon on PATH'), image(0.42)),
  'long-fixes': ready(
    check('sidecar', long(1), {
      status: 'failed',
      detail: `${long(2)} is not installed.`,
      fix: { kind: 'command', command: COMMAND }
    })
  ),
  downloading: snapshot([], {
    health: { state: 'blocked', checks: [check('docker', 'Docker'), image(0.42)] }
  }),
  'long-setup': snapshot([], {
    health: {
      state: 'blocked',
      checks: [
        check('sidecar', long(1), {
          status: 'failed',
          detail: `${long(2)} is not installed.`,
          fix: { kind: 'command', command: COMMAND }
        })
      ]
    }
  }),
  'long-names': snapshot(
    [at('gone', long(2), running, { removedWorkspace: long(3) }), at('rest', long(4), paused)],
    {
      focused: { id: 'ws-long', name: long(1), local: true },
      orphans: [orphan('r1', long(5), { workspaceName: long(6) })]
    }
  ),
  'markup-orphans': snapshot([space()], {
    orphans: [orphan('r1', '<img src=x onerror="window.injected=true">', { workspaceName: '<b>docs</b>' })]
  }),
  'with-remote': withRemote(running),
  /** As `with-remote`, once `Build box` stopped answering. */
  'remote-failed': withRemote({ kind: 'failed', message: 'The computer is not answering.' }),
  /** The focused workspace has no computer, so the running one of another is shown. */
  'none-here': snapshot([
    space({ id: 'docs', name: 'docs', workspace: { id: 'ws-docs', name: 'docs' } }),
    at('bot', 'Research bot', running)
  ]),
  /** `limit-reached`, but `docs` cannot be suspended, so the No room list offers to stop it. */
  'limit-no-suspend': (({ spaces, ...rest }) => ({
    ...rest,
    spaces: spaces.map((s) => (s.id === 'docs' ? { ...s, can: { ...s.can, suspend: false } } : s))
  }))(SCENARIOS['limit-reached']),
  /** `app` is paused and asked for, with every place taken. */
  'paused-while-full': snapshot([
    space({ status: paused, lease: asks }),
    at('bot', 'Research bot', running),
    at('web', 'web', running),
    at('far', 'worker', running)
  ])
} satisfies Record<string, Snapshot>
