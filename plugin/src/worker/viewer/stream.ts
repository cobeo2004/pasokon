// One open viewer stream: response head, records, the end and abort.

import type { AgentAction, FrameCodec, Profile } from '../../protocol.ts'
import { failureForAnswer } from '../daemon/errors.ts'
import type { Deps, StreamCall } from '../deps.ts'
import type { Connection } from '../sidecar/supervisor.ts'
import { createRecordReader, type DaemonEndWhy, type FrameRecord } from './records.ts'

export const MAX_ERROR_BYTES = 64 * 1024

export type StreamHandlers = {
  onRefused: (failure: ReturnType<typeof failureForAnswer>) => void
  onOpened: (viewerId: string) => void
  onFrame: (frame: FrameRecord) => void
  onAgent: (actions: AgentAction[]) => void
  onEnded: (why: DaemonEndWhy) => void
  onBroken: () => void
  onClosed: () => void
}

export type ViewerStream = { abort(): void }

export function openViewerStream(options: {
  deps: Deps
  connection: Connection
  spaceId: string
  profile: Profile
  codecs: FrameCodec[]
  handlers: StreamHandlers
}): ViewerStream {
  const { deps, connection, handlers } = options
  const reader = createRecordReader()
  let head: number | null = null
  let closed = false
  let terminal = false
  let aborted = false
  let sawOpened = false
  let errorBytes = 0
  const errorChunks: Uint8Array[] = []
  let handle: { abort(): void } | null = null

  const stop = (): void => {
    terminal = true
    closed = true
    try {
      handle?.abort()
    } catch {
      // already gone
    }
  }

  const parseError = (status: number): void => {
    terminal = true
    closed = true
    let parsed: unknown
    try {
      const joined = new Uint8Array(errorBytes)
      let at = 0
      for (const chunk of errorChunks) {
        joined.set(chunk, at)
        at += chunk.length
      }
      parsed = JSON.parse(new TextDecoder().decode(joined))
    } catch {
      parsed = undefined
    }
    handlers.onRefused(failureForAnswer(status, parsed))
  }

  const finish = (): void => {
    if (closed) return
    closed = true
    if (head === null) {
      terminal = true
      handlers.onClosed()
      return
    }
    if (head !== 200) {
      parseError(head)
      return
    }
    if (!terminal) {
      terminal = true
      handlers.onClosed()
    }
  }

  const call: StreamCall = {
    port: connection.port,
    method: 'POST',
    path: `/v1/operator/spaces/${encodeURIComponent(options.spaceId)}/viewer`,
    headers: {
      Authorization: `Bearer ${connection.token}`,
      'Content-Type': 'application/json'
    },
    body: JSON.stringify({ profile: options.profile, codecs: options.codecs }),
    onHead: (status) => {
      if (closed) return
      head = status
    },
    onData: (bytes) => {
      if (closed || terminal) return
      if (head === null) return
      if (head !== 200) {
        errorBytes += bytes.length
        if (errorBytes > MAX_ERROR_BYTES) {
          stop()
          parseError(head)
          return
        }
        errorChunks.push(bytes)
        return
      }
      const records = reader.push(bytes)
      for (const record of records) {
        if (closed || terminal) return
        if (record.type === 'opened') {
          if (sawOpened) {
            terminal = true
            handlers.onBroken()
            return
          }
          sawOpened = true
          handlers.onOpened(record.viewerId)
        } else if (record.type === 'frame') {
          handlers.onFrame(record)
        } else if (record.type === 'agent') {
          handlers.onAgent(record.actions)
        } else {
          terminal = true
          handlers.onEnded(record.why)
          return
        }
      }
      if (!terminal && reader.failed()) {
        terminal = true
        handlers.onBroken()
      }
    },
    onEnd: finish
  }

  handle = deps.stream(call)
  if (closed) handle.abort()

  return {
    abort() {
      if (aborted) return
      aborted = true
      closed = true
      terminal = true
      try {
        handle?.abort()
      } catch {
        // already gone
      }
    }
  }
}
