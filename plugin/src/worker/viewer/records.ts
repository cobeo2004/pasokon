// Bytes of the daemon's viewer stream -> records. Pure: no timers, no network.

import { LIMITS, type AgentAction, type AgentActionKind, type FrameCodec } from '../../protocol.ts'

export const MAX_HEADER_BYTES = 4 * 1024
export const MAX_PAYLOAD_BYTES = 184_320

export type DaemonEndWhy = 'space_stopped' | 'stream_failed' | 'replaced' | 'closing'

export type FrameRecord = {
  type: 'frame'
  epoch: number
  codec: FrameCodec
  key: boolean
  width: number
  height: number
  timestampUs: number
  payload: Uint8Array
}

export type ViewerRecord =
  | { type: 'opened'; viewerId: string }
  | { type: 'agent'; actions: AgentAction[] }
  | FrameRecord
  | { type: 'ended'; why: DaemonEndWhy }

export type RecordReader = {
  /** Every whole record in the bytes given, in order. Empty when more bytes are needed. */
  push(bytes: Uint8Array): ViewerRecord[]
  /** True once the stream broke: an over-long length, bad JSON, unknown shape or bad first record. */
  failed(): boolean
}

type HeaderRecord =
  | { type: 'opened'; viewerId: string }
  | { type: 'agent'; actions: AgentAction[] }
  | {
      type: 'frame'
      epoch: number
      codec: FrameCodec
      key: boolean
      width: number
      height: number
      timestampUs: number
    }
  | { type: 'ended'; why: DaemonEndWhy }

const END_WHYS = new Set(['space_stopped', 'stream_failed', 'replaced', 'closing'])
const AGENT_KINDS = new Set<AgentActionKind>([
  'move', 'click', 'double_click', 'right_click', 'drag', 'scroll', 'type', 'key'
])
const isObject = (value: unknown): value is Record<string, unknown> =>
  typeof value === 'object' && value !== null && !Array.isArray(value)
const isWhole = (value: unknown): value is number =>
  typeof value === 'number' && Number.isInteger(value) && value >= 0
const isUnit = (value: unknown): value is number =>
  typeof value === 'number' && Number.isFinite(value) && value >= 0 && value <= 1

function decodeAction(value: unknown): AgentAction | null {
  if (!isObject(value)) return null
  const { seq, at, kind, x, y, toX, toY } = value
  if (!isWhole(seq) || !isWhole(at)) return null
  if (typeof kind !== 'string' || !AGENT_KINDS.has(kind as AgentActionKind)) return null
  const place = x === null && y === null
    ? { x: null, y: null }
    : isUnit(x) && isUnit(y) ? { x, y } : null
  if (!place) return null
  const base = { seq, at, kind: kind as AgentActionKind, x: place.x, y: place.y }
  if (toX === undefined && toY === undefined) return base
  if (kind !== 'drag' || !isUnit(toX) || !isUnit(toY)) return null
  return { ...base, toX, toY }
}

function decodeActions(value: unknown): AgentAction[] | null {
  if (!Array.isArray(value) || value.length > LIMITS.maxAgentActions) return null
  const actions = value.map(decodeAction)
  return actions.includes(null) ? null : (actions as AgentAction[])
}

function decodeHeader(bytes: Uint8Array): HeaderRecord | null {
  let parsed: unknown
  try {
    parsed = JSON.parse(new TextDecoder().decode(bytes))
  } catch {
    return null
  }
  if (!isObject(parsed)) return null
  if (parsed.type === 'opened') {
    if (typeof parsed.viewerId !== 'string' || parsed.viewerId.length === 0) return null
    return { type: 'opened', viewerId: parsed.viewerId }
  }
  if (parsed.type === 'frame') {
    const { epoch, codec, key, width, height, timestampUs } = parsed
    if (!isWhole(epoch) || (codec !== 'h264' && codec !== 'jpeg')) return null
    if (typeof key !== 'boolean' || !isWhole(width) || !isWhole(height) || !isWhole(timestampUs)) {
      return null
    }
    return { type: 'frame', epoch, codec, key, width, height, timestampUs }
  }
  if (parsed.type === 'ended') {
    if (typeof parsed.why !== 'string' || !END_WHYS.has(parsed.why)) return null
    return { type: 'ended', why: parsed.why as DaemonEndWhy }
  }
  if (parsed.type === 'agent') {
    const actions = decodeActions(parsed.actions)
    if (!actions) return null
    return { type: 'agent', actions }
  }
  return null
}

export function createRecordReader(): RecordReader {
  const chunks: Uint8Array[] = []
  let first = 0
  let offset = 0
  let available = 0
  let sawOpened = false
  let sawEnded = false
  let broken = false

  function byteAt(index: number): number {
    let left = index
    for (let i = first; i < chunks.length; i++) {
      const chunk = chunks[i]!
      const at = i === first ? offset : 0
      const len = chunk.length - at
      if (left < len) return chunk[at + left]!
      left -= len
    }
    return 0
  }

  function u32(pos: number): number {
    return (
      ((byteAt(pos) << 24) | (byteAt(pos + 1) << 16) | (byteAt(pos + 2) << 8) | byteAt(pos + 3)) >>> 0
    )
  }

  function advance(length: number): void {
    let left = length
    while (left > 0 || (first < chunks.length && offset >= chunks[first]!.length)) {
      if (first >= chunks.length) break
      const chunk = chunks[first]!
      const room = chunk.length - offset
      if (room === 0) {
        first++
        offset = 0
        continue
      }
      if (left < room) {
        offset += left
        left = 0
        break
      }
      left -= room
      first++
      offset = 0
    }
    if (first > 0) {
      chunks.splice(0, first)
      first = 0
    }
    available -= length
  }

  function take(length: number): Uint8Array {
    if (length === 0) return new Uint8Array(0)
    const chunk = chunks[first]!
    if (chunk.length - offset >= length) {
      const out = chunk.subarray(offset, offset + length)
      advance(length)
      return out
    }
    const out = new Uint8Array(length)
    let written = 0
    let i = first
    let at = offset
    let left = length
    while (left > 0 && i < chunks.length) {
      const current = chunks[i]!
      const part = Math.min(left, current.length - at)
      out.set(current.subarray(at, at + part), written)
      written += part
      left -= part
      i++
      at = 0
    }
    advance(length)
    return out
  }

  return {
    push(bytes) {
      if (broken || sawEnded) return []
      if (bytes.length > 0) {
        chunks.push(bytes)
        available += bytes.length
      }
      const records: ViewerRecord[] = []
      while (!broken && !sawEnded && available >= 8) {
        const headerLen = u32(0)
        const payloadLen = u32(4)
        if (headerLen > MAX_HEADER_BYTES || payloadLen > MAX_PAYLOAD_BYTES) {
          broken = true
          break
        }
        const total = 8 + headerLen + payloadLen
        if (available < total) break
        advance(8)
        const headerBytes = take(headerLen)
        const payload = take(payloadLen)
        const header = decodeHeader(headerBytes)
        if (!header) {
          broken = true
          break
        }
        if (!sawOpened) {
          if (header.type !== 'opened') {
            broken = true
            break
          }
          sawOpened = true
          records.push(header)
          continue
        }
        if (header.type === 'opened') {
          broken = true
          break
        }
        if (header.type === 'ended') {
          sawEnded = true
          records.push(header)
          break
        }
        if (header.type === 'agent') {
          if (payloadLen !== 0) {
            broken = true
            break
          }
          records.push(header)
          continue
        }
        records.push({ ...header, payload })
      }
      return records
    },
    failed: () => broken
  }
}
