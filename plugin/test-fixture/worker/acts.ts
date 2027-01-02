// The `fixture.*` requests: what a test or a shot tells the stand-in to do, and reads back.

import type { OrcaWorkerApi } from 'orca/worker'
import type { Result, SpaceStatus, ViewerEnd } from '../../src/protocol.ts'
import { done, fail } from '../../src/ui/core/result.ts'
import { APPROVAL_SAVED, APPROVAL_SCENARIOS } from '../approval-scenarios.ts'
import { PROJECT_SCENARIOS } from '../project-scenarios.ts'
import { SCENARIOS, type ScenarioName } from '../scenarios.ts'
import type { ScriptedAct } from '../scripted.ts'
import { SIDEBAR_SCENARIOS } from '../sidebar-scenarios.ts'
import { VAULT_SAVED, VAULT_SCENARIOS } from '../vault-scenarios.ts'
import type { ApprovalAct, Approvals } from './approvals.ts'
import { projectAct, projectReset, type ProjectAct } from './project.ts'
import type { Call, Requests } from './requests.ts'
import { gone, unknown, type State } from './state.ts'
import type { Streams, Told } from './stream.ts'
import { loadVault, vaultAct, type VaultAct } from './vault.ts'
import type { registerViewer } from './viewer.ts'

const ALL = { ...SCENARIOS, ...SIDEBAR_SCENARIOS, ...PROJECT_SCENARIOS, ...VAULT_SCENARIOS, ...APPROVAL_SCENARIOS }
const SAVED = { ...VAULT_SAVED, ...APPROVAL_SAVED }

/** What `fixture.act` can be told to do, so a test or a shot can reach a state on purpose. */
export type Act =
  | { do: 'skip_seq' | 'new_epoch' }
  /** No pictures, for the viewer there is and any later one, until `resume`. */
  | { do: 'stall' | 'resume' }
  /** Every request fails, heartbeats included, and nothing is posted, until `online`. */
  | { do: 'offline' | 'online' }
  | { do: 'end'; why: ViewerEnd }
  /** The agent does this on the computer watched. An empty list says to hide the pointer. */
  | { do: 'agent'; actions: Told[]; apartMs?: number }
  | { do: 'rate_limited'; times?: number; retryAfterMs?: number }
  | { do: 'stale_lease'; times?: number }
  /** A new page key, as a restart of the worker writes. */
  | { do: 'page_key' }
  /** A Mac that cannot encrypt: every read of the key fails, and none is asked for. */
  | { do: 'no_secrets' }
  | ScriptedAct
  | ProjectAct
  | VaultAct
  | ApprovalAct
  /** pasokon's health becomes that scenario's, and nothing else changes. */
  | { do: 'health'; like: ScenarioName }
  /** One computer's status becomes this, as while pasokon works on it. A viewer of it may end. */
  | { do: 'status'; spaceId: string; status: SpaceStatus }

declare module 'orca' {
  interface PluginRequests {
    'fixture.set': { input: { name: string }; output: Result }
    /** Every request the UI made, oldest first. */
    'fixture.calls': { output: Call[] }
    'fixture.clear': { output: Result }
    'fixture.act': { input: Act; output: Result }
  }
}

export function registerActs(
  orca: OrcaWorkerApi,
  state: State,
  streams: Streams,
  viewers: ReturnType<typeof registerViewer>,
  requests: Requests,
  approvals: Approvals
): void {
  orca.panels.handle('fixture.set', async ({ name }) => {
    if (!Object.hasOwn(ALL, name)) return fail('invalid_input', `There is no scenario ${name}.`)
    await loadVault(state, SAVED[name as keyof typeof SAVED] ?? [])
    projectReset(state)
    approvals.stop()
    state.load(ALL[name as keyof typeof ALL])
    viewers.clearRateLimit()
    streams.unstall()
    streams.watchable()
    state.publish()
    return done(null)
  })
  orca.panels.handle('fixture.calls', () => requests.calls())
  orca.panels.handle('fixture.clear', () => {
    requests.clear()
    return done(null)
  })
  orca.panels.handle('fixture.act', (act) => {
    if (act.do === 'refuse' || act.do === 'logs' || act.do === 'connect') {
      state.script.set(act)
    } else if (act.do === 'page_key') {
      requests.pageKey.renew()
    } else if (act.do === 'no_secrets') {
      requests.pageKey.cannotKeep()
    } else if (act.do === 'project' || act.do === 'job') {
      return projectAct(state, act)
    } else if (act.do === 'vault' || act.do === 'credential_used' || act.do === 'credential_gone' || act.do === 'left_over') {
      return vaultAct(state, approvals, act)
    } else if (act.do === 'approval' || act.do === 'approval_end') {
      return approvals.act(act)
    } else if (act.do === 'stall' || act.do === 'resume') {
      streams.stall(act.do === 'stall')
    } else if (act.do === 'offline' || act.do === 'online') {
      state.setOffline(act.do === 'offline')
    } else if (act.do === 'rate_limited') {
      viewers.rateLimit(act.times ?? 1, act.retryAfterMs ?? 2000)
    } else if (act.do === 'stale_lease') {
      state.staleFor(act.times ?? 1)
    } else if (act.do === 'health') {
      state.setHealth(act.like)
      state.publish()
    } else if (act.do === 'status') {
      const space = state.find(act.spaceId)
      if (!space) return unknown()
      space.status = act.status
      streams.watchable()
      state.publish()
    } else {
      if (!streams.current()) return gone()
      if (act.do === 'end') streams.end(act.why)
      else if (act.do === 'agent') streams.agent(act.actions, act.apartMs)
      else if (act.do === 'skip_seq') streams.skipSeq()
      else streams.newEpoch()
    }
    return done(null)
  })
}
