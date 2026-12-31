// Operator HTTP requests to the daemon: the token stays in the header and is never logged.

import type { Failure } from '../../protocol.ts'
import type { Deps } from '../deps.ts'
import type { Connection } from '../sidecar/supervisor.ts'
import { backendFailed, failureForAnswer, notReady } from './errors.ts'

export const MAX_RESPONSE_BYTES = 8 * 1024 * 1024
export const TIMEOUTS = { change: 110_000, poll: 40_000, rest: 15_000 } as const

export type ClientAnswer = { ok: true; body: unknown } | { ok: false; error: Failure }

export type Client = {
  ready(): boolean
  port(): number | null
  get(path: string, timeoutMs?: number): Promise<ClientAnswer>
  post(path: string, body: unknown, timeoutMs?: number): Promise<ClientAnswer>
  put(path: string, body: unknown, timeoutMs?: number): Promise<ClientAnswer>
}

export function createClient({ deps, connection }: { deps: Deps; connection: () => Connection | null }): Client {
  function send(method: 'GET' | 'POST' | 'PUT', path: string, body: unknown, timeoutMs: number): Promise<ClientAnswer> {
    const conn = connection()
    if (!conn) return Promise.resolve({ ok: false, error: notReady() })
    let payload: string | null = null
    if (body !== undefined) {
      try {
        payload = JSON.stringify(body)
      } catch {
        return Promise.resolve({ ok: false, error: backendFailed() })
      }
    }
    return new Promise<ClientAnswer>((resolve) => {
      let settled = false
      let handle: { abort(): void } | null = null
      let timer: (() => void) | null = null
      const finish = (answer: ClientAnswer): void => {
        if (settled) return
        settled = true
        timer?.()
        timer = null
        resolve(answer)
      }
      const headers: Record<string, string> = {
        Authorization: `Bearer ${conn.token}`,
        'Content-Type': 'application/json'
      }
      try {
        handle = deps.http({
          port: conn.port,
          method,
          path: `/v1/operator${path}`,
          headers,
          body: payload,
          maxBytes: MAX_RESPONSE_BYTES,
          onDone: (outcome) => {
            if (settled) return
            if (outcome.kind === 'too_large') {
              finish({ ok: false, error: backendFailed() })
              return
            }
            if (outcome.kind === 'error') {
              finish({ ok: false, error: notReady() })
              return
            }
            if (connection()?.run !== conn.run) {
              // An answer of a run that has been replaced is dropped.
              finish({ ok: false, error: notReady() })
              return
            }
            let parsed: unknown
            let parsedOk = false
            try {
              parsed = JSON.parse(outcome.body)
              parsedOk = true
            } catch {
              parsed = undefined
            }
            if (outcome.status >= 200 && outcome.status < 300) {
              finish(parsedOk ? { ok: true, body: parsed } : { ok: false, error: backendFailed() })
              return
            }
            finish({
              ok: false,
              error: failureForAnswer(outcome.status, parsedOk ? parsed : undefined)
            })
          }
        })
      } catch {
        finish({ ok: false, error: backendFailed() })
        return
      }
      if (settled) return
      timer = deps.clock.setTimer(() => {
        if (settled) return
        settled = true
        timer = null
        handle?.abort()
        resolve({ ok: false, error: notReady() })
      }, timeoutMs)
    })
  }

  return {
    ready: () => connection() !== null,
    port: () => connection()?.port ?? null,
    get: (path, timeoutMs = TIMEOUTS.rest) => send('GET', path, undefined, timeoutMs),
    post: (path, body, timeoutMs = TIMEOUTS.change) => send('POST', path, body, timeoutMs),
    put: (path, body, timeoutMs = TIMEOUTS.change) => send('PUT', path, body, timeoutMs)
  }
}
