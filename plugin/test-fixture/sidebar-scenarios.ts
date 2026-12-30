// More Snapshots, for the sidebar's own parts: a download, things too long for 280 px, markup in
// left-over computers, a remote computer and a paused one with no room to start.

import type { Orphan, Snapshot, Space, SpaceStatus } from '../src/protocol.ts'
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

export const SIDEBAR_SCENARIOS = {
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
  'with-remote': snapshot([
    space(),
    at('far', 'Build box', running, { backend: 'remote' }),
    at('bot', 'Research bot', paused)
  ]),
  /** `app` is paused and asked for, with every place taken. */
  'paused-while-full': snapshot([
    space({ status: paused, lease: asks }),
    at('bot', 'Research bot', running),
    at('web', 'web', running),
    at('far', 'worker', running)
  ])
} satisfies Record<string, Snapshot>
