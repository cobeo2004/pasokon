// One place that registers every request of the contract, typed by PluginRequests.

import type { PluginRequestOutput, PluginRequests } from 'orca'
import type { OrcaWorkerApi, PanelRequestContext } from 'orca/worker'
import type { HealthCheck } from '../../protocol.ts'
import type { Client } from '../daemon/client.ts'
import { backendFailed } from '../daemon/errors.ts'
import type { Clipboard, Clock, Files } from '../deps.ts'
import type { PageKey } from '../page-key.ts'
import type { TokenStore } from '../remote/store.ts'
import type { RemoteTokens } from '../remote/tokens.ts'
import type { Publisher } from '../state/publisher.ts'
import type { ViewerSlot } from '../viewer/slot.ts'
import type { VaultService } from '../vault/vault.ts'
import type { Workspaces } from '../workspaces/list.ts'
import { failed } from './input.ts'
import { createClipboardRequests } from './clipboard.ts'
import { createExternalRequests } from './external.ts'
import { createLaterRequests } from './later.ts'
import { createLeaseRequests } from './lease.ts'
import { createLogsRequests } from './logs.ts'
import { createPageKeyGuard, isGuarded } from './page-guard.ts'
import { createProjectRequests } from './project.ts'
import { createSetupRequests } from './setup.ts'
import { createSpaceRequests } from './spaces.ts'
import { createTabRequests } from './tab.ts'
import { createVaultRequests } from './vault.ts'
import { createViewerRequests } from './viewer.ts'

type ContractKey = Exclude<keyof PluginRequests, `fixture.${string}`>

type Handler<K extends ContractKey> = (
  input: unknown,
  context: PanelRequestContext
) => PluginRequestOutput<K> | Promise<PluginRequestOutput<K>>

type Handlers = { [K in ContractKey]: Handler<K> }

export type RequestParts = {
  orca: OrcaWorkerApi
  client: Client
  workspaces: Workspaces
  clock: Clock
  publisher: Publisher
  files: Files
  clipboard: Clipboard
  recheckSetup: () => void
  restartSidecar: () => Promise<void>
  healthChecks: () => readonly HealthCheck[]
  log: (line: string) => void
  viewerSlot: ViewerSlot
  tokenStore: TokenStore
  remoteTokens: RemoteTokens
  pageKey: PageKey
  vault: VaultService
}

export function registerRequests(parts: RequestParts): void {
  const { orca, client, workspaces, publisher, files } = parts
  const checkPageKey = createPageKeyGuard(parts.pageKey)
  const spaces = createSpaceRequests({
    client,
    workspaces,
    publisher,
    store: parts.tokenStore,
    remoteTokens: parts.remoteTokens
  })
  const lease = createLeaseRequests({ client })
  const setup = createSetupRequests({
    recheckSetup: parts.recheckSetup,
    checks: parts.healthChecks,
    clipboard: parts.clipboard,
    restartSidecar: parts.restartSidecar
  })
  const tab = createTabRequests({ orca, client, workspaces, publisher, files })
  const later = createLaterRequests()
  const logs = createLogsRequests({ client })
  const clipboard = createClipboardRequests({ client })
  const project = createProjectRequests({ client, workspaces, clock: parts.clock })
  const vault = createVaultRequests(parts.vault)
  const external = createExternalRequests({ client })
  const viewer = createViewerRequests({ slot: parts.viewerSlot, client, publisher })

  const handlers: Handlers = {
    'state.get': () => publisher.get(),
    'setup.recheck': () => setup.recheck(),
    'setup.run': (input) => setup.run(input),
    'setup.copyCommand': (input) => setup.copyCommand(input),
    'space.create': (input) => spaces.create(input),
    'space.run': (input) => spaces.run(input),
    'space.logs': (input) => logs.logs(input),
    'orphan.run': (input) => spaces.orphanRun(input),
    'lease.take': (input) => lease.take(input),
    'lease.handBack': (input) => lease.handBack(input),
    'viewer.open': (input, context) => viewer.open(input, context),
    'viewer.setProfile': (input) => viewer.setProfile(input),
    'viewer.heartbeat': (input) => viewer.heartbeat(input),
    'viewer.close': (input) => viewer.close(input),
    'viewer.input': (input) => viewer.input(input),
    'tab.open': (input) => tab.open(input),
    'external.prepare': (input) => external.prepare(input),
    'clipboard.send': (input) => clipboard.send(input),
    'clipboard.fetch': (input) => clipboard.fetch(input),
    'teleport.apps': (input) => later.teleportApps(input),
    'teleport.plan': (input) => later.teleportPlan(input),
    'teleport.run': (input) => later.teleportRun(input),
    'project.run': (input) => project.run(input),
    'project.output': (input) => project.output(input),
    'project.port': (input) => project.port(input),
    'credential.list': (input) => vault.list(input),
    'credential.save': (input) => vault.save(input),
    'credential.delete': (input) => vault.delete(input),
    'credential.answer': (input) => vault.answer(input),
    'credential.revoke': () => vault.revoke(),
    'credential.leftOver': (input) => vault.leftOver(input)
  }

  const register = orca.panels.handle as unknown as (
    name: string,
    handler: (input: unknown, context: PanelRequestContext) => unknown
  ) => void

  for (const name of Object.keys(handlers) as ContractKey[]) {
    register(String(name), async (input: unknown, context: PanelRequestContext) => {
      try {
        if (isGuarded(name)) {
          const refused = await checkPageKey(name, input)
          if (refused !== null) return refused
        }
        return await handlers[name](input, context)
      } catch {
        parts.log(`request ${String(name)} failed`)
        if (name === 'state.get') return publisher.peek()
        if (name === 'viewer.heartbeat') {
          return { rev: publisher.heartbeatRev(), viewer: 'gone' }
        }
        return failed(backendFailed())
      }
    })
  }
}
