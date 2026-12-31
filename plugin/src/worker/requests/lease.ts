// lease.take and lease.handBack.

import type { PluginRequests } from 'orca'
import type { Failure, Lease } from '../../protocol.ts'
import { errorText, fail, done } from '../../ui/core/result.ts'
import { TIMEOUTS, type Client } from '../daemon/client.ts'
import { backendFailed, mapDaemonFailure, notReady } from '../daemon/errors.ts'
import { failed, invalid, isRecord, isString, isWhole } from './input.ts'

type Output<K extends keyof PluginRequests> = PluginRequests[K]['output']

export function createLeaseRequests({ client }: { client: Client }) {
  async function take(raw: unknown): Promise<Output<'lease.take'>> {
    if (!isRecord(raw)) return invalid()
    const { spaceId } = raw
    if (!isString(spaceId) || spaceId.length === 0) return invalid()
    if (!client.ready()) return failed(notReady())
    const answer = await client.post(
      `/spaces/${encodeURIComponent(spaceId)}/take`,
      {},
      TIMEOUTS.change
    )
    if (!answer.ok) return failed(answer.error)
    if (!isRecord(answer.body) || !isRecord(answer.body.lease)) return failed(backendFailed())
    const lease = answer.body.lease as unknown as Lease
    const value: { lease: Lease; startError?: Failure } = { lease }
    if (answer.body.startError !== undefined && answer.body.startError !== null) {
      const start = answer.body.startError
      if (!isRecord(start) || !isString(start.code)) return failed(backendFailed())
      value.startError = mapDaemonFailure(start.code, start.message)
    }
    return done(value)
  }

  async function handBack(raw: unknown): Promise<Output<'lease.handBack'>> {
    if (!isRecord(raw)) return invalid()
    const { spaceId, epoch, note } = raw
    if (!isString(spaceId) || spaceId.length === 0) return invalid()
    if (!isWhole(epoch) || epoch < 0) return invalid()
    if (!isString(note)) return invalid()
    if ([...note].length > 2000) return fail('invalid_input', errorText('invalid_input'))
    if (!client.ready()) return failed(notReady())
    const answer = await client.post(
      `/spaces/${encodeURIComponent(spaceId)}/hand-back`,
      { epoch, note },
      TIMEOUTS.change
    )
    if (!answer.ok) return failed(answer.error)
    if (!isRecord(answer.body) || !isRecord(answer.body.lease)) return failed(backendFailed())
    return done({ lease: answer.body.lease as unknown as Lease })
  }

  return { take, handBack }
}
