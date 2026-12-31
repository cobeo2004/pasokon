// external.prepare: asks the daemon for a one-time external viewer address; the url is never logged.

import type { PluginRequests } from 'orca'
import { done } from '../../ui/core/result.ts'
import type { Client } from '../daemon/client.ts'
import { backendFailed, notReady } from '../daemon/errors.ts'
import { failed, invalid, isRecord, isString, isWhole } from './input.ts'

type Output = PluginRequests['external.prepare']['output']

const TIMEOUT_MS = 30_000
const URL_PATTERN = /^http:\/\/127\.0\.0\.1:(\d{1,5})\/x\/[0-9a-f]{64}$/

export function createExternalRequests({ client }: { client: Client }) {
  async function prepare(raw: unknown): Promise<Output> {
    if (!isRecord(raw) || !isString(raw.spaceId) || raw.spaceId.length === 0) return invalid()
    if (!client.ready()) return failed(notReady())
    const port = client.port()
    if (port === null) return failed(notReady())
    const answer = await client.post(
      `/spaces/${encodeURIComponent(raw.spaceId)}/external`,
      {},
      TIMEOUT_MS
    )
    if (!answer.ok) return failed(answer.error)
    if (!isRecord(answer.body)) return failed(backendFailed())
    const { url, expiresAt } = answer.body
    if (!isString(url) || !isWhole(expiresAt) || expiresAt < 0) return failed(backendFailed())
    const match = URL_PATTERN.exec(url)
    if (!match || match[1] !== String(port)) return failed(backendFailed())
    return done({ url, expiresAt })
  }

  return { prepare }
}
