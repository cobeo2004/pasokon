// The requests of the contract that have nothing behind them yet. Every one is answered.

import type { PluginRequests } from 'orca'
import { done } from '../../ui/core/result.ts'
import type { Publisher } from '../state/publisher.ts'
import { invalid, isRecord, isString, isWhole } from './input.ts'

type Output<K extends keyof PluginRequests> = PluginRequests[K]['output']

const NOT_YET = "This isn't here yet."
const notYet = (): { ok: false; error: { code: 'not_supported'; message: string } } => ({
  ok: false,
  error: { code: 'not_supported', message: NOT_YET }
})
const PROFILES = new Set(['panel', 'tab', 'idle'])
const CODECS = new Set(['h264', 'jpeg'])
const MODS = new Set(['shift', 'control', 'alt', 'meta'])
const BUTTONS = new Set(['left', 'middle', 'right'])

const isNumber = (value: unknown): value is number =>
  typeof value === 'number' && Number.isFinite(value)

const isMods = (value: unknown): boolean =>
  Array.isArray(value) && value.every((mod) => typeof mod === 'string' && MODS.has(mod))

function isInputEvent(value: unknown): boolean {
  if (!isRecord(value)) return false
  switch (value.kind) {
    case 'move':
      return isNumber(value.x) && isNumber(value.y) && isMods(value.mods)
    case 'button':
      return (
        typeof value.button === 'string' &&
        BUTTONS.has(value.button) &&
        typeof value.down === 'boolean' &&
        isNumber(value.x) &&
        isNumber(value.y) &&
        isMods(value.mods)
      )
    case 'scroll':
      return (
        isNumber(value.x) &&
        isNumber(value.y) &&
        isNumber(value.dx) &&
        isNumber(value.dy) &&
        isMods(value.mods)
      )
    case 'key':
      return (
        typeof value.key === 'string' &&
        typeof value.code === 'string' &&
        typeof value.down === 'boolean' &&
        typeof value.repeat === 'boolean' &&
        isMods(value.mods)
      )
    default:
      return false
  }
}

export function createLaterRequests({ publisher }: { publisher: Publisher }) {
  async function viewerOpen(raw: unknown): Promise<Output<'viewer.open'>> {
    if (!isRecord(raw)) return invalid()
    const { spaceId, profile, codecs, takeOver } = raw
    if (!isString(spaceId) || spaceId.length === 0) return invalid()
    if (!isString(profile) || !PROFILES.has(profile)) return invalid()
    if (!Array.isArray(codecs) || codecs.length < 1 || codecs.length > 2) return invalid()
    if (!codecs.every((codec) => typeof codec === 'string' && CODECS.has(codec))) return invalid()
    if (typeof takeOver !== 'boolean') return invalid()
    return notYet()
  }

  async function viewerSetProfile(raw: unknown): Promise<Output<'viewer.setProfile'>> {
    if (!isRecord(raw)) return invalid()
    if (!isString(raw.viewerId) || raw.viewerId.length === 0) return invalid()
    if (!isString(raw.profile) || !PROFILES.has(raw.profile)) return invalid()
    return notYet()
  }

  async function viewerInput(raw: unknown): Promise<Output<'viewer.input'>> {
    if (!isRecord(raw)) return invalid()
    if (!isString(raw.viewerId) || raw.viewerId.length === 0) return invalid()
    if (!isWhole(raw.epoch) || raw.epoch < 0) return invalid()
    if (!Array.isArray(raw.events) || raw.events.length > 64) return invalid()
    if (!raw.events.every(isInputEvent)) return invalid()
    return notYet()
  }

  function viewerHeartbeat(): Output<'viewer.heartbeat'> {
    return { rev: publisher.heartbeatRev(), viewer: 'gone' }
  }

  async function viewerClose(raw: unknown): Promise<Output<'viewer.close'>> {
    if (!isRecord(raw)) return invalid()
    if (!isString(raw.viewerId) || raw.viewerId.length === 0) return invalid()
    return done(null)
  }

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

  return {
    viewerOpen,
    viewerSetProfile,
    viewerInput,
    viewerHeartbeat,
    viewerClose,
    externalPrepare,
    clipboardSend,
    clipboardFetch,
    teleportApps,
    teleportPlan,
    teleportRun,
    spaceLogs
  }
}
