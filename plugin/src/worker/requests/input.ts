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

/** What a request of the contract answers while nothing is behind it. */
export const notYet = <T = never>(): Result<T> => failed({ code: 'not_supported', message: "This isn't here yet." })
