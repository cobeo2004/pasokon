// clipboard.send and clipboard.fetch: only the byte size crosses the worker.

import type { PluginRequests } from 'orca'
import { done } from '../../ui/core/result.ts'
import type { Client } from '../daemon/client.ts'
import { backendFailed, notReady } from '../daemon/errors.ts'
import { failed, invalid, isRecord, isString, isWhole } from './input.ts'

type Output = PluginRequests['clipboard.send']['output']

const TIMEOUT_MS = 30_000

export function createClipboardRequests({ client }: { client: Client }) {
  async function move(raw: unknown, op: 'send' | 'fetch'): Promise<Output> {
    if (!isRecord(raw) || !isString(raw.spaceId) || raw.spaceId.length === 0) return invalid()
    if (!client.ready()) return failed(notReady())
    const answer = await client.post(
      `/spaces/${encodeURIComponent(raw.spaceId)}/clipboard/${op}`,
      {},
      TIMEOUT_MS
    )
    if (!answer.ok) return failed(answer.error)
    if (!isRecord(answer.body)) return failed(backendFailed())
    const { bytes } = answer.body
    if (!isWhole(bytes) || bytes < 0) return failed(backendFailed())
    return done({ bytes })
  }

  async function send(raw: unknown): Promise<Output> {
    return move(raw, 'send')
  }

  async function fetch(raw: unknown): Promise<Output> {
    return move(raw, 'fetch')
  }

  return { send, fetch }
}
