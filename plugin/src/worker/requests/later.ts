// The requests of the contract that have nothing behind them yet. Every one is answered.

import type { PluginRequests } from 'orca'
import { invalid, isRecord, isString } from './input.ts'

type Output<K extends keyof PluginRequests> = PluginRequests[K]['output']

const NOT_YET = "This isn't here yet."
const notYet = (): { ok: false; error: { code: 'not_supported'; message: string } } => ({
  ok: false,
  error: { code: 'not_supported', message: NOT_YET }
})

export function createLaterRequests() {
  async function externalPrepare(raw: unknown): Promise<Output<'external.prepare'>> {
    if (!isRecord(raw) || !isString(raw.spaceId) || raw.spaceId.length === 0) return invalid()
    return notYet()
  }

  async function clipboardSend(raw: unknown): Promise<Output<'clipboard.send'>> {
    if (!isRecord(raw) || !isString(raw.spaceId) || raw.spaceId.length === 0) return invalid()
    return notYet()
  }

  async function clipboardFetch(raw: unknown): Promise<Output<'clipboard.fetch'>> {
    if (!isRecord(raw) || !isString(raw.spaceId) || raw.spaceId.length === 0) return invalid()
    return notYet()
  }

  async function teleportApps(raw: unknown): Promise<Output<'teleport.apps'>> {
    if (!isRecord(raw) || !isString(raw.spaceId) || raw.spaceId.length === 0) return invalid()
    return notYet()
  }

  async function teleportPlan(raw: unknown): Promise<Output<'teleport.plan'>> {
    if (!isRecord(raw)) return invalid()
    if (!isString(raw.spaceId) || raw.spaceId.length === 0) return invalid()
    if (!isString(raw.appId) || raw.appId.length === 0) return invalid()
    return notYet()
  }

  async function teleportRun(raw: unknown): Promise<Output<'teleport.run'>> {
    if (!isRecord(raw)) return invalid()
    if (!isString(raw.spaceId) || raw.spaceId.length === 0) return invalid()
    if (!isString(raw.planId) || raw.planId.length === 0) return invalid()
    if (!Array.isArray(raw.include) || !raw.include.every((item) => typeof item === 'string')) {
      return invalid()
    }
    return notYet()
  }

  async function spaceLogs(raw: unknown): Promise<Output<'space.logs'>> {
    if (!isRecord(raw) || !isString(raw.spaceId) || raw.spaceId.length === 0) return invalid()
    return notYet()
  }

  return { externalPrepare, clipboardSend, clipboardFetch, teleportApps, teleportPlan, teleportRun, spaceLogs }
}
