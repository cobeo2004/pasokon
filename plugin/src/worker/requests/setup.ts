// setup.recheck, setup.run and setup.copyCommand.

import type { PluginRequests } from 'orca'
import type { HealthCheck } from '../../protocol.ts'
import { done } from '../../ui/core/result.ts'
import type { Clipboard } from '../deps.ts'
import { backendFailed } from '../daemon/errors.ts'
import { failed, invalid, isCheckId, isRecord } from './input.ts'

type Output<K extends keyof PluginRequests> = PluginRequests[K]['output']

export function createSetupRequests({
  recheckSetup,
  checks,
  clipboard
}: {
  recheckSetup: () => void
  checks: () => readonly HealthCheck[]
  clipboard: Clipboard
}) {
  async function recheck(): Promise<Output<'setup.recheck'>> {
    recheckSetup()
    return done(null)
  }

  async function run(raw: unknown): Promise<Output<'setup.run'>> {
    if (!isRecord(raw) || !isCheckId(raw.check)) return invalid()
    // No setup action exists yet.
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
