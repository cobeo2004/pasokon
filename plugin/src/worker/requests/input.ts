// Small edge checks and result helpers shared by the request handlers.

import type { CheckId, Failure, Result } from '../../protocol.ts'
import { invalidInput } from '../daemon/errors.ts'

export const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === 'object' && value !== null && !Array.isArray(value)

export const isString = (value: unknown): value is string => typeof value === 'string'

export const isWhole = (value: unknown): value is number =>
  typeof value === 'number' && Number.isInteger(value)

const CHECKS: readonly CheckId[] = ['orca', 'sidecar', 'path', 'docker', 'memory', 'image', 'lume', 'secrets']

export const isCheckId = (value: unknown): value is CheckId =>
  typeof value === 'string' && (CHECKS as readonly string[]).includes(value)

export const invalid = <T = never>(): Result<T> => ({ ok: false, error: invalidInput() })

export const failed = <T = never>(error: Failure): Result<T> => ({ ok: false, error })

/** The lines and truncated flag of a logs or project output answer, or null for any other body. */
export const linesAnswer = (body: unknown): { lines: string[]; truncated: boolean } | null => {
  if (!isRecord(body)) return null
  const { lines, truncated } = body
  if (!Array.isArray(lines) || !lines.every((line) => typeof line === 'string')) return null
  if (typeof truncated !== 'boolean') return null
  return { lines, truncated }
}

/** What a request of the contract answers while nothing is behind it. */
export const notYet = <T = never>(): Result<T> => failed({ code: 'not_supported', message: "This isn't here yet." })
