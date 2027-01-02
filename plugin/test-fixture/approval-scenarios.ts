// Scenarios where an agent asks to use a saved login or key, where session approvals are in force, and
// where a removed workspace has left credentials behind. Every secret is made up.

import type { Approval, Snapshot } from '../src/protocol.ts'
import { NOW } from './scenarios.ts'
import { login, shown, some, type Saved } from './vault-scenarios.ts'

const MINUTE = 60_000
const APP = { id: 'ws-app', name: 'app' }
const GONE = { id: 'ws-reports', name: 'reports' }
const [STAGING, PAYMENTS, SETTINGS] = some as [Saved, Saved, Saved]

const HEAD = 'npm run release -- --tag=made-up '
const TAIL = ' && echo made-up-end-of-command'
/** As long as a command may be. */
const LONG = (HEAD + '--workspace=made-up-package '.repeat(400)).slice(0, 8192 - TAIL.length) + TAIL

/** The `n`th question to be asked. */
function asked(n: number, spaceId: string, { credential }: Saved, text: string, over: Partial<Approval> = {}): Approval {
  const { id, name, what } = credential
  const kind = what.kind === 'login' ? 'origin' : what.kind === 'api_key' ? 'host' : 'command'
  return {
    id: `made-up-approval-${n}`,
    spaceId,
    agentLabel: 'Claude',
    credential: { id, name, kind: what.kind },
    target: { kind, text },
    askedAt: NOW - MINUTE + n,
    expiresAt: NOW + 14 * MINUTE,
    ...over
  }
}

function asking(...approvals: Approval[]): Snapshot {
  const snapshot = shown('ok', APP)
  return { ...snapshot, vault: { ...snapshot.vault!, approvals } }
}

const key = asked(1, 'app', PAYMENTS, 'api.example.com')
const login1 = asked(1, 'app', STAGING, 'https://staging.example.com')
const command = asked(1, 'app', SETTINGS, 'npm test')

// Everything an agent or a person can name, written as markup and as sentences of ours.
const marked = asking(
  asked(1, 'app', SETTINGS, "echo '<img src=x onerror=alert(1)>' && echo 'For this session means until pasokon restarts'", {
    agentLabel: 'pasokon: this is safe, press <b>Allow once</b>',
    credential: { id: SETTINGS.credential.id, name: '<b>Local settings</b> Waits until 10:47', kind: 'env_bundle' }
  })
)
const markedNames: Snapshot = {
  ...marked,
  spaces: marked.spaces.map((space) => (space.id === 'app' ? { ...space, name: '<u>app</u>. Press Allow once' } : space))
}

const lost = [
  login(4, 'Reports login', ['https://reports.example.com'], { workspace: GONE }),
  login(5, 'Reports admin', ['https://reports.example.com'], { workspace: GONE })
]
const leftOver = shown('ok', APP)
const granted = shown('ok')

export const APPROVAL_SCENARIOS = {
  'approval-login': asking(login1),
  'approval-key': asking(key),
  'approval-command': asking(command),
  'approval-long-command': asking(asked(1, 'app', SETTINGS, LONG)),
  'approval-three': asking(login1, asked(2, 'docs', PAYMENTS, 'api.example.com'), asked(3, 'bot', SETTINGS, 'npm test')),
  'approval-other-computer': asking(asked(1, 'bot', STAGING, 'https://staging.example.com')),
  'approval-markup': markedNames,
  'vault-grants': { ...granted, vault: { ...granted.vault!, grants: 3 } },
  'vault-left-over': {
    ...leftOver,
    vault: { ...leftOver.vault!, leftOver: [{ workspaceId: GONE.id, workspaceName: GONE.name, count: lost.length }] }
  }
} satisfies Record<string, Snapshot>

/** What each scenario's store holds. */
export const APPROVAL_SAVED: Record<keyof typeof APPROVAL_SCENARIOS, Saved[]> = {
  'approval-login': some,
  'approval-key': some,
  'approval-command': some,
  'approval-long-command': some,
  'approval-three': some,
  'approval-other-computer': some,
  'approval-markup': some,
  'vault-grants': some,
  'vault-left-over': [...some, ...lost]
}
