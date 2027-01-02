// The five viewer requests: their checks, ordering and answers.

import type { PluginRequests } from 'orca'
import { LIMITS, type FrameCodec, type Profile } from '../../protocol.ts'
import { done, errorText, fail } from '../../ui/core/result.ts'
import { TIMEOUTS, type Client } from '../daemon/client.ts'
import type { Publisher } from '../state/publisher.ts'
import type { ViewerSlot } from '../viewer/slot.ts'
import { failed, invalid, isRecord, isString, isWhole } from './input.ts'

type Output<K extends keyof PluginRequests> = PluginRequests[K]['output']

export const INPUT_TIMEOUT_MS = 10_000
const PROFILES = new Set(['panel', 'tab', 'idle'])
const CODECS = new Set(['h264', 'jpeg'])
const MODS = new Set(['shift', 'control', 'alt', 'meta'])
const BUTTONS = new Set(['left', 'middle', 'right'])
const MAX_TEXT_CHARS = 64
const MAX_SCROLL_PIXELS = 100_000
const MOVE_KEYS = ['kind', 'x', 'y', 'mods']
const BUTTON_KEYS = ['kind', 'button', 'down', 'x', 'y', 'mods']
const SCROLL_KEYS = ['kind', 'x', 'y', 'dx', 'dy', 'mods']
const KEY_KEYS = ['kind', 'key', 'code', 'down', 'repeat', 'mods']

const isNumber = (value: unknown): value is number => typeof value === 'number' && Number.isFinite(value)
const isUnit = (value: unknown): boolean => isNumber(value) && value >= 0 && value <= 1
const isMods = (value: unknown): boolean =>
  Array.isArray(value) && value.every((mod) => typeof mod === 'string' && MODS.has(mod))
const onlyKeys = (value: Record<string, unknown>, keys: readonly string[]): boolean =>
  Object.keys(value).length === keys.length && keys.every((key) => Object.hasOwn(value, key))
const chars = (value: string): number => [...value].length

function isInputEvent(value: unknown): boolean {
  if (!isRecord(value)) return false
  switch (value.kind) {
    case 'move':
      return onlyKeys(value, MOVE_KEYS) && isUnit(value.x) && isUnit(value.y) && isMods(value.mods)
    case 'button':
      return (
        onlyKeys(value, BUTTON_KEYS) &&
        typeof value.button === 'string' && BUTTONS.has(value.button) &&
        typeof value.down === 'boolean' && isUnit(value.x) && isUnit(value.y) && isMods(value.mods)
      )
    case 'scroll':
      return (
        onlyKeys(value, SCROLL_KEYS) && isUnit(value.x) && isUnit(value.y) && isNumber(value.dx) &&
        isNumber(value.dy) && Math.abs(value.dx) <= MAX_SCROLL_PIXELS &&
        Math.abs(value.dy) <= MAX_SCROLL_PIXELS && isMods(value.mods)
      )
    case 'key':
      return (
        onlyKeys(value, KEY_KEYS) && isString(value.key) && isString(value.code) &&
        chars(value.key) <= MAX_TEXT_CHARS && chars(value.code) <= MAX_TEXT_CHARS &&
        typeof value.down === 'boolean' && typeof value.repeat === 'boolean' && isMods(value.mods)
      )
    default:
      return false
  }
}

const viewerGone = () => fail('viewer_gone', errorText('viewer_gone'))

function serial<T>(
  queues: Map<string, Promise<void>>,
  key: string,
  run: () => Promise<T>
): Promise<T> {
  const prior = queues.get(key) ?? Promise.resolve()
  const next = prior.then(run, run)
  const tail = next.then(() => {}, () => {})
  queues.set(key, tail)
  void tail.then(() => {
    if (queues.get(key) === tail) queues.delete(key)
  })
  return next
}

export function createViewerRequests({
  slot,
  client,
  publisher
}: {
  slot: ViewerSlot
  client: Client
  publisher: Publisher
}) {
  const profileQueues = new Map<string, Promise<void>>()
  const inputQueues = new Map<string, Promise<void>>()

  async function open(raw: unknown, context: { panel: { id: string }; signal: AbortSignal }): Promise<Output<'viewer.open'>> {
    if (!isRecord(raw)) return invalid()
    const { spaceId, profile, codecs, takeOver } = raw
    if (!isString(spaceId) || spaceId.length === 0) return invalid()
    if (!isString(profile) || !PROFILES.has(profile)) return invalid()
    if (!Array.isArray(codecs) || codecs.length < 1 || codecs.length > 2) return invalid()
    if (!codecs.every((codec) => typeof codec === 'string' && CODECS.has(codec))) return invalid()
    if (new Set(codecs).size !== codecs.length) return invalid()
    if (typeof takeOver !== 'boolean') return invalid()
    // The page may have closed while the page key was checked; it must not take the picture away.
    if (context.signal.aborted) return viewerGone()
    return slot.open(
      { spaceId, profile: profile as Profile, codecs: codecs as FrameCodec[], takeOver },
      { panel: context.panel.id, signal: context.signal }
    )
  }

  async function setProfile(raw: unknown): Promise<Output<'viewer.setProfile'>> {
    if (!isRecord(raw)) return invalid()
    if (!isString(raw.viewerId) || raw.viewerId.length === 0) return invalid()
    if (!isString(raw.profile) || !PROFILES.has(raw.profile)) return invalid()
    const viewerId = raw.viewerId
    const profile = raw.profile as Profile
    if (!slot.matches(viewerId)) return viewerGone()
    return serial(profileQueues, viewerId, async () => {
      if (!slot.matches(viewerId)) return viewerGone()
      const answer = await client.post(
        `/viewers/${encodeURIComponent(viewerId)}/profile`,
        { profile },
        TIMEOUTS.change
      )
      if (!answer.ok) return failed(answer.error)
      slot.rememberProfile(viewerId, profile)
      return done(null)
    })
  }

  function heartbeat(raw: unknown): Output<'viewer.heartbeat'> {
    const rev = publisher.heartbeatRev()
    if (!isRecord(raw)) return { rev, viewer: 'gone' }
    const viewerId = raw.viewerId
    if (viewerId !== null && !isString(viewerId)) return { rev, viewer: 'gone' }
    const live = slot.heartbeat(viewerId, raw.needKey === true)
    return { rev, viewer: live ? 'live' : 'gone' }
  }

  async function close(raw: unknown): Promise<Output<'viewer.close'>> {
    if (!isRecord(raw) || !isString(raw.viewerId) || raw.viewerId.length === 0) return invalid()
    slot.close(raw.viewerId)
    return done(null)
  }

  async function input(raw: unknown): Promise<Output<'viewer.input'>> {
    if (!isRecord(raw)) return invalid()
    const { viewerId, epoch, events } = raw
    if (!isString(viewerId) || viewerId.length === 0) return invalid()
    if (!isWhole(epoch) || epoch < 0) return invalid()
    if (!Array.isArray(events) || events.length > LIMITS.maxInputEvents) return invalid()
    if (!events.every(isInputEvent)) return invalid()
    if (!slot.matches(viewerId)) return viewerGone()
    const batch = { epoch, events }
    return serial(inputQueues, viewerId, async () => {
      if (!slot.matches(viewerId)) return viewerGone()
      const answer = await client.post(
        `/viewers/${encodeURIComponent(viewerId)}/input`,
        batch,
        INPUT_TIMEOUT_MS
      )
      if (!answer.ok) return failed(answer.error)
      return done(null)
    })
  }

  return { open, setProfile, heartbeat, close, input }
}
