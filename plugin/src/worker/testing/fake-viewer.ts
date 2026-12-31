// The fake daemon's viewer record stream and viewer hub.

import type { ServerResponse } from 'node:http'

export type FakeStreamRecord = { header: Record<string, unknown>; payload?: Uint8Array }

export type FakeStreamPlan = {
  status?: number
  contentType?: string
  /** The viewer id in the opened record. `auto` makes one; absent/false sends no opened record. */
  opened?: string | 'auto' | false
  records?: FakeStreamRecord[]
  /** End the response once everything above is written. */
  end?: boolean
}

export type FakeViewerStream = {
  readonly id: string
  readonly closed: boolean
  write(header: Record<string, unknown>, payload?: Uint8Array): void
  frame(over?: Record<string, unknown>, payload?: Uint8Array): void
  ended(why: 'space_stopped' | 'stream_failed' | 'replaced' | 'closing'): void
  /** Ends the HTTP body without an ended record. */
  end(): void
  /** Drops the connection. */
  destroy(): void
}

export function encodeViewerRecord(header: Record<string, unknown>, payload: Uint8Array = new Uint8Array(0)): Uint8Array {
  const headerBytes = new TextEncoder().encode(JSON.stringify(header))
  const out = new Uint8Array(8 + headerBytes.length + payload.length)
  const view = new DataView(out.buffer)
  view.setUint32(0, headerBytes.length, false)
  view.setUint32(4, payload.length, false)
  out.set(headerBytes, 8)
  out.set(payload, 8 + headerBytes.length)
  return out
}

const joinBytes = (chunks: readonly Uint8Array[]): Uint8Array => {
  let length = 0
  for (const chunk of chunks) length += chunk.length
  const out = new Uint8Array(length)
  let at = 0
  for (const chunk of chunks) {
    out.set(chunk, at)
    at += chunk.length
  }
  return out
}

export class FakeViewerHub {
  readonly streams: FakeViewerStream[] = []
  private readonly active = new Set<string>()
  private count = 0

  open(res: ServerResponse, plan: FakeStreamPlan = {}): FakeViewerStream {
    const id = plan.opened === 'auto' ? `viewer-${++this.count}` : typeof plan.opened === 'string' ? plan.opened : `stream-${++this.count}`
    let closed = false
    let finished = false
    const forget = (): void => {
      if (finished) return
      finished = true
      closed = true
      this.active.delete(id)
    }
    res.on('close', forget)
    const stream: FakeViewerStream = {
      id,
      get closed() { return closed },
      write: (header, payload) => {
        if (closed) return
        res.write(encodeViewerRecord(header, payload))
      },
      frame: (over = {}, payload = new Uint8Array(0)) => {
        stream.write(
          { type: 'frame', epoch: 1, codec: 'h264', key: true, width: 1280, height: 800, timestampUs: 1000, ...over },
          payload
        )
      },
      ended: (why) => {
        if (closed) return
        res.write(encodeViewerRecord({ type: 'ended', why }))
        closed = true
        this.active.delete(id)
        try { res.end() } catch { /* already gone */ }
      },
      end: () => {
        if (closed) return
        closed = true
        try { res.end() } catch { /* already gone */ }
      },
      destroy: () => {
        if (closed) return
        closed = true
        try { res.destroy() } catch { /* already gone */ }
      }
    }
    res.writeHead(plan.status ?? 200, { 'content-type': plan.contentType ?? 'application/octet-stream' })
    const chunks: Uint8Array[] = []
    if (typeof plan.opened === 'string') {
      this.active.add(id)
      chunks.push(encodeViewerRecord({ type: 'opened', viewerId: id }))
    }
    for (const record of plan.records ?? []) chunks.push(encodeViewerRecord(record.header, record.payload))
    if (chunks.length > 0) res.write(joinBytes(chunks))
    if (plan.end) {
      stream.end()
    }
    this.streams.push(stream)
    return stream
  }

  known(id: string): boolean {
    return this.active.has(id)
  }
}
