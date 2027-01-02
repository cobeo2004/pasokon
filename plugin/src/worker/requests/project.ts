// The project sync, setup and preview port requests. Nothing is behind them yet.

import type { PluginRequests } from 'orca'
import { invalid, isRecord, isString, isWhole } from './input.ts'

type Output<K extends keyof PluginRequests> = PluginRequests[K]['output']

const OPS = ['sync', 'setup', 'start', 'stop', 'cancel', 'dismiss'] as const
type ProjectOp = (typeof OPS)[number]

const NOT_YET = "This isn't here yet."
const notYet = (): { ok: false; error: { code: 'not_supported'; message: string } } => ({
  ok: false,
  error: { code: 'not_supported', message: NOT_YET }
})

const isNonEmpty = (value: unknown): value is string => isString(value) && value.length > 0

const isOp = (value: unknown): value is ProjectOp =>
  typeof value === 'string' && (OPS as readonly string[]).includes(value)

const isWorkspaceId = (op: ProjectOp, value: unknown): boolean =>
  op === 'sync' || op === 'setup' ? isNonEmpty(value) : value === null

const isPort = (value: unknown): value is number | null =>
  value === null || (isWhole(value) && value >= 1024 && value <= 49151)

export function createProjectRequests() {
  async function run(raw: unknown): Promise<Output<'project.run'>> {
    if (!isRecord(raw)) return invalid()
    if (!isNonEmpty(raw.spaceId)) return invalid()
    if (!isOp(raw.op)) return invalid()
    if (!isWorkspaceId(raw.op, raw.workspaceId)) return invalid()
    if (!isNonEmpty(raw.pageKey)) return invalid()
    return notYet()
  }

  async function output(raw: unknown): Promise<Output<'project.output'>> {
    if (!isRecord(raw) || !isNonEmpty(raw.spaceId)) return invalid()
    return notYet()
  }

  async function port(raw: unknown): Promise<Output<'project.port'>> {
    if (!isRecord(raw) || !isNonEmpty(raw.spaceId)) return invalid()
    if (!isNonEmpty(raw.pageKey)) return invalid()
    if (!isPort(raw.port)) return invalid()
    return notYet()
  }

  return { run, output, port }
}
