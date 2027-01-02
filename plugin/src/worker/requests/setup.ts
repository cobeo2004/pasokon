// setup.recheck, setup.run and setup.copyCommand.

import type { PluginRequests } from 'orca'
import type { HealthCheck } from '../../protocol.ts'
import { done } from '../../ui/core/result.ts'
import type { Clipboard } from '../deps.ts'
import { backendFailed } from '../daemon/errors.ts'
import { RESTART_LABEL } from '../state/health.ts'
import { failed, invalid, isCheckId, isRecord } from './input.ts'

type Output<K extends keyof PluginRequests> = PluginRequests[K]['output']

export function createSetupRequests({
  recheckSetup,
  checks,
  clipboard,
  restartSidecar
}: {
  recheckSetup: () => void
  checks: () => readonly HealthCheck[]
  clipboard: Clipboard
  restartSidecar: () => Promise<void>
}) {
  async function recheck(): Promise<Output<'setup.recheck'>> {
    recheckSetup()
    return done(null)
  }

  async function run(raw: unknown): Promise<Output<'setup.run'>> {
    if (!isRecord(raw) || !isCheckId(raw.check)) return invalid()
    if (raw.check === 'sidecar') {
      const row = checks().find((check) => check.id === 'sidecar')
      if (row?.fix?.kind === 'action' && row.fix.label === RESTART_LABEL) {
        void restartSidecar()
        return done(null)
      }
    }
    return invalid()
  }

  async function copyCommand(raw: unknown): Promise<Output<'setup.copyCommand'>> {
    if (!isRecord(raw) || !isCheckId(raw.check)) return invalid()
    const found = checks().find((check) => check.id === raw.check)
    if (!found || !found.fix || found.fix.kind !== 'command') return invalid()
    const ok = await clipboard.copy(found.fix.command)
    if (!ok) return failed(backendFailed())
    return done(null)
  }

  return { recheck, run, copyCommand }
}
