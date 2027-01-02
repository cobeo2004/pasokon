// space.create, space.run and orphan.run.

import type { PluginRequests } from 'orca'
import { errorText, fail, done } from '../../ui/core/result.ts'
import { TIMEOUTS, type Client } from '../daemon/client.ts'
import { backendFailed, notReady } from '../daemon/errors.ts'
import type { TokenStore } from '../remote/store.ts'
import type { RemoteTokens } from '../remote/tokens.ts'
import type { Publisher } from '../state/publisher.ts'
import type { Workspaces } from '../workspaces/list.ts'
import { failed, invalid, isRecord, isString } from './input.ts'

type Output<K extends keyof PluginRequests> = PluginRequests[K]['output']
type WorkspaceBinding = { id: string; name: string; path: string }

const RUN_OPS = new Set(['start', 'restart', 'suspend', 'resume', 'stop', 'reset', 'delete', 'keep'])
const ORPHAN_OPS = new Set(['reattach', 'stop', 'delete'])
export const REMOTE_CREATE_TIMEOUT_MS = 45_000
const REMOTE_DELETE_TIMEOUT_MS = 2_000

export function createSpaceRequests({
  client,
  workspaces,
  publisher,
  store,
  remoteTokens
}: {
  client: Client
  workspaces: Workspaces
  publisher: Publisher
  store: TokenStore
  remoteTokens: RemoteTokens
}) {
  async function create(raw: unknown): Promise<Output<'space.create'>> {
    if (!isRecord(raw)) return invalid()
    const { name, workspaceId, source } = raw
    if (!isString(name) || !isRecord(source)) return invalid()
    if (source.kind !== 'docker' && source.kind !== 'remote') return invalid()
    const trimmed = name.trim()
    if (trimmed.length === 0 || [...trimmed].length > 80) return invalid()
    if (workspaceId !== null && !isString(workspaceId)) return invalid()
    let remote: { url: string; token: string } | null = null
    if (source.kind === 'remote') {
      if (!isString(source.url) || !isString(source.token)) return invalid()
      const url = source.url.trim()
      const token = source.token.trim()
      if (url.length === 0 || token.length === 0) return invalid()
      remote = { url, token }
    }
    if (!client.ready()) return failed(notReady())
    let workspace: WorkspaceBinding | null = null
    if (workspaceId !== null) {
      const row = workspaces.findLocal(workspaceId)
      if (!row) return fail('no_local_workspace', errorText('no_local_workspace'))
      workspace = { id: row.id, name: row.name, path: row.path }
    }
    if (remote !== null) return createRemote(name, workspace, remote.url, remote.token)
    const answer = await client.post('/spaces', { name, workspace }, TIMEOUTS.change)
    if (!answer.ok) return failed(answer.error)
    if (!isRecord(answer.body) || !isString(answer.body.spaceId)) return failed(backendFailed())
    return done({ spaceId: answer.body.spaceId })
  }

  async function createRemote(
    name: string,
    workspace: WorkspaceBinding | null,
    url: string,
    token: string
  ): Promise<Output<'space.create'>> {
    if (!(await store.protected())) {
      return fail('backend_failed', 'Orca cannot keep the token safe on this Mac, so nothing was added.')
    }
    let outcome: Output<'space.create'> = failed(backendFailed())
    await remoteTokens.create(async () => {
      const answer = await client.post(
        '/spaces',
        { name, workspace, remote: { url, token } },
        REMOTE_CREATE_TIMEOUT_MS
      )
      if (!answer.ok) {
        outcome = failed(answer.error)
        return null
      }
      if (!isRecord(answer.body) || !isString(answer.body.spaceId)) {
        outcome = failed(backendFailed())
        return null
      }
      const spaceId = answer.body.spaceId
      try {
        await store.save(spaceId, token)
      } catch {
        try {
          await client.post(
            `/spaces/${encodeURIComponent(spaceId)}/run`,
            { op: 'delete' },
            REMOTE_DELETE_TIMEOUT_MS
          )
        } catch {
          // The computer was never added from the person's point of view; the delete is best effort.
        }
        outcome = fail(
          'backend_failed',
          'Orca could not save the token, so the computer was not added. Try again.'
        )
        return null
      }
      outcome = done({ spaceId })
      return { spaceId }
    })
    return outcome
  }

  async function run(raw: unknown): Promise<Output<'space.run'>> {
    if (!isRecord(raw)) return invalid()
    const { spaceId, op } = raw
    if (!isString(spaceId) || spaceId.length === 0) return invalid()
    if (!isString(op) || !RUN_OPS.has(op)) return invalid()
    if (!client.ready()) return failed(notReady())
    const answer = await client.post(
      `/spaces/${encodeURIComponent(spaceId)}/run`,
      { op },
      TIMEOUTS.change
    )
    if (!answer.ok) return failed(answer.error)
    return done(null)
  }

  async function orphanRun(raw: unknown): Promise<Output<'orphan.run'>> {
    if (!isRecord(raw)) return invalid()
    const { runtimeId, op } = raw
    if (!isString(runtimeId) || runtimeId.length === 0) return invalid()
    if (!isString(op) || !ORPHAN_OPS.has(op)) return invalid()
    if (!client.ready()) return failed(notReady())
    let body: { op: string; name?: string } = { op }
    if (op === 'reattach') {
      const orphan = publisher.peek().orphans.find((candidate) => candidate.runtimeId === runtimeId)
      if (!orphan) return fail('space_not_found', errorText('space_not_found'))
      body = { op: 'reattach', name: orphan.label }
    }
    const answer = await client.post(
      `/orphans/${encodeURIComponent(runtimeId)}/run`,
      body,
      TIMEOUTS.change
    )
    if (!answer.ok) return failed(answer.error)
    if (!isRecord(answer.body) || !(answer.body.spaceId === null || isString(answer.body.spaceId))) {
      return failed(backendFailed())
    }
    return done({ spaceId: answer.body.spaceId })
  }

  return { create, run, orphanRun }
}
