// The real loopback HTTP pieces: one JSON request/answer and one streaming request.

import { request as nodeRequest } from 'node:http'
import type { Http, HttpCall, HttpOutcome, Stream, StreamCall } from './deps.ts'

export const realHttp: Http = (call: HttpCall) => {
  let settled = false
  const finish = (outcome: HttpOutcome): void => {
    if (settled) return
    settled = true
    call.onDone(outcome)
  }
  let request: ReturnType<typeof nodeRequest>
  try {
    request = nodeRequest(
      {
        host: '127.0.0.1',
        port: call.port,
        path: call.path,
        method: call.method,
        headers: call.headers,
        agent: false
      },
      (res) => {
        res.setEncoding('utf8')
        let body = ''
        let bytes = 0
        const encoder = new TextEncoder()
        res.on('data', (chunk: string) => {
          if (settled) return
          bytes += encoder.encode(String(chunk)).length
          if (bytes > call.maxBytes) {
            finish({ kind: 'too_large' })
            res.destroy()
            request.destroy()
            return
          }
          body += String(chunk)
        })
        res.on('end', () => finish({ kind: 'response', status: res.statusCode ?? 0, body }))
        res.on('aborted', () => finish({ kind: 'error' }))
        res.on('error', () => finish({ kind: 'error' }))
      }
    )
  } catch {
    queueMicrotask(() => finish({ kind: 'error' }))
    return { abort() {} }
  }
  request.on('error', () => finish({ kind: 'error' }))
  if (call.body !== null) {
    try {
      request.write(call.body)
    } catch {
      finish({ kind: 'error' })
    }
  }
  request.end()
  return {
    abort: () => {
      try {
        request.destroy()
      } catch {
        // already gone
      }
    }
  }
}

export const realStream: Stream = (call: StreamCall) => {
  let settled = false
  const finish = (): void => {
    if (settled) return
    settled = true
    call.onEnd()
  }
  let request: ReturnType<typeof nodeRequest> | null = null
  try {
    request = nodeRequest(
      {
        host: '127.0.0.1',
        port: call.port,
        path: call.path,
        method: call.method,
        headers: call.headers,
        agent: false
      },
      (res) => {
        if (settled) return
        call.onHead(res.statusCode ?? 0)
        if (settled) return
        res.on('data', (chunk: Uint8Array) => {
          if (settled) return
          try {
            call.onData(chunk)
          } catch {
            request?.destroy()
            finish()
          }
        })
        res.on('end', finish)
        res.on('aborted', finish)
        res.on('error', finish)
        res.on('close', finish)
      }
    )
  } catch {
    queueMicrotask(finish)
    return { abort() {} }
  }
  request.on('error', finish)
  request.on('close', finish)
  if (call.body !== null) {
    try {
      request.write(call.body)
    } catch {
      finish()
    }
  }
  request.end()
  return {
    abort: () => {
      try {
        request?.destroy()
      } catch {
        // already gone
      }
      finish()
    }
  }
}
