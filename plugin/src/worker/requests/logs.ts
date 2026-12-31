// space.logs: the daemon's last console lines for a Space; the lines are never logged.

import type { PluginRequests } from 'orca'
import { done } from '../../ui/core/result.ts'
import type { Client } from '../daemon/client.ts'
import { backendFailed, notReady } from '../daemon/errors.ts'
import { failed, invalid, isRecord, isString } from './input.ts'

type Output = PluginRequests['space.logs']['output']

export function createLogsRequests({ client }: { client: Client }) {
  async function logs(raw: unknown): Promise<Output> {
    if (!isRecord(raw) || !isString(raw.spaceId) || raw.spaceId.length === 0) return invalid()
    if (!client.ready()) return failed(notReady())
    const answer = await client.get(`/spaces/${encodeURIComponent(raw.spaceId)}/logs`)
    if (!answer.ok) return failed(answer.error)
    if (!isRecord(answer.body)) return failed(backendFailed())
    const { lines, truncated } = answer.body
    if (!Array.isArray(lines) || !lines.every((line) => typeof line === 'string')) {
      return failed(backendFailed())
    }
    if (typeof truncated !== 'boolean') return failed(backendFailed())
    return done({ lines, truncated })
  }

  return { logs }
}
