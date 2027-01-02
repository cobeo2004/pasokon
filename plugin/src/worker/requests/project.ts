// The project sync, setup, server and preview port requests; nothing of input or output is logged.

import type { PluginRequests } from 'orca'
import { done, errorText, fail } from '../../ui/core/result.ts'
import type { Client, ClientAnswer } from '../daemon/client.ts'
import { backendFailed, notReady } from '../daemon/errors.ts'
import type { Clock } from '../deps.ts'
import { within } from '../within.ts'
import type { Workspaces } from '../workspaces/list.ts'
import { failed, invalid, isRecord, isString, isWhole, linesAnswer } from './input.ts'

type Output<K extends keyof PluginRequests> = PluginRequests[K]['output']

const OPS = ['sync', 'setup', 'start', 'stop', 'cancel', 'dismiss'] as const
type ProjectOp = (typeof OPS)[number]
// Longer than the service's own longest, or its real answer would be lost: to stop, 15 s to reach the
// computer and 10 s to stop; to open a port, 3 s to look at it, 15 s to open and 15 s to close again.
const RUN_TIMEOUT_MS = 30_000
const PORT_TIMEOUT_MS = 40_000

const isNonEmpty = (value: unknown): value is string => isString(value) && value.length > 0

const isOp = (value: unknown): value is ProjectOp =>
  typeof value === 'string' && (OPS as readonly string[]).includes(value)

const isWorkspaceId = (op: ProjectOp, value: unknown): boolean =>
  op === 'sync' || op === 'setup' ? isNonEmpty(value) : value === null

const isPort = (value: unknown): value is number | null =>
  value === null || (isWhole(value) && value >= 1024 && value <= 49151)

type WorkspaceBody = { id: string; name: string; path: string }
type FailedAnswer = Extract<ClientAnswer, { ok: false }>

export function createProjectRequests({
  client,
  workspaces,
  clock
}: {
  client: Client
  workspaces: Workspaces
  clock: Clock
}) {
  const failureOf = (answer: FailedAnswer) =>
    answer.daemonCode === 'human_in_control'
      ? { code: 'human_in_control' as const, message: answer.error.message }
      : answer.error

  async function workspaceFor(id: string): Promise<WorkspaceBody | null> {
    let row = workspaces.findLocal(id)
    if (!row) {
      // Orca may not answer, and a copy must not start long after the page has given up.
      await within(clock, () => workspaces.refresh()).catch(() => null)
      row = workspaces.findLocal(id)
    }
    return row ? { id: row.id, name: row.name, path: row.path } : null
  }

  async function run(raw: unknown): Promise<Output<'project.run'>> {
    if (!isRecord(raw)) return invalid()
    if (!isNonEmpty(raw.spaceId)) return invalid()
    if (!isOp(raw.op)) return invalid()
    if (!isWorkspaceId(raw.op, raw.workspaceId)) return invalid()
    if (!client.ready()) return failed(notReady())
    let workspace: WorkspaceBody | null = null
    if (raw.op === 'sync' || raw.op === 'setup') {
      workspace = await workspaceFor(raw.workspaceId as string)
      if (!workspace) return fail('no_local_workspace', errorText('no_local_workspace'))
    }
    const answer = await client.post(
      `/spaces/${encodeURIComponent(raw.spaceId)}/project/run`,
      { op: raw.op, workspace },
      RUN_TIMEOUT_MS
    )
    if (!answer.ok) return failed(failureOf(answer))
    if (!isRecord(answer.body)) return failed(backendFailed())
    return done(null)
  }

  async function output(raw: unknown): Promise<Output<'project.output'>> {
    if (!isRecord(raw) || !isNonEmpty(raw.spaceId)) return invalid()
    if (!client.ready()) return failed(notReady())
    const answer = await client.get(`/spaces/${encodeURIComponent(raw.spaceId)}/project/output`)
    if (!answer.ok) return failed(failureOf(answer))
    const parsed = linesAnswer(answer.body)
    if (!parsed) return failed(backendFailed())
    return done(parsed)
  }

  async function port(raw: unknown): Promise<Output<'project.port'>> {
    if (!isRecord(raw) || !isNonEmpty(raw.spaceId)) return invalid()
    if (!isPort(raw.port)) return invalid()
    if (!client.ready()) return failed(notReady())
    const answer = await client.put(
      `/spaces/${encodeURIComponent(raw.spaceId)}/port`,
      { port: raw.port },
      PORT_TIMEOUT_MS
    )
    if (!answer.ok) return failed(failureOf(answer))
    if (!isRecord(answer.body)) return failed(backendFailed())
    return done(null)
  }

  return { run, output, port }
}
