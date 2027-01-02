// Turns a daemon error code or HTTP answer into the contract's Failure. Never includes a token
// and only the fixed texts of the UI for codes it invents.

import type { ErrorCode, Failure } from '../../protocol.ts'
import { errorText } from '../../ui/core/result.ts'

const KEPT: ReadonlySet<string> = new Set<ErrorCode>([
  'space_not_found',
  'space_not_running',
  'space_busy',
  'space_limit_reached',
  'not_enough_memory',
  'stale_lease',
  'viewer_gone',
  'invalid_input',
  'backend_failed',
  'sync_too_large',
  'sync_failed',
  'manifest_invalid',
  'port_blocked'
])

const text = (value: unknown): string | null => (typeof value === 'string' && value.length > 0 ? value : null)

export const notReady = (): Failure => ({ code: 'not_ready', message: errorText('not_ready') })
export const backendFailed = (): Failure => ({ code: 'backend_failed', message: errorText('backend_failed') })
export const invalidInput = (): Failure => ({ code: 'invalid_input', message: errorText('invalid_input') })

/** Maps a daemon error code and message through the contract's table. */
export function mapDaemonFailure(code: unknown, message: unknown): Failure {
  const said = text(message)
  const name = typeof code === 'string' ? code : ''
  if (KEPT.has(name)) return { code: name as ErrorCode, message: said ?? errorText(name as ErrorCode) }
  if (name === 'file_too_large') return { code: 'too_large', message: said ?? errorText('too_large') }
  if (name === 'path_not_allowed') return { code: 'invalid_input', message: said ?? errorText('invalid_input') }
  if (name === 'human_in_control') return { code: 'space_busy', message: said ?? errorText('space_busy') }
  if (name === 'daemon_not_running' || name === 'version_mismatch') return notReady()
  return backendFailed()
}

/** The code text of a service error envelope, or null when there was none. */
export function envelopeCode(parsed: unknown): string | null {
  if (!parsed || typeof parsed !== 'object' || !('error' in parsed)) return null
  const detail = (parsed as { error?: unknown }).error
  if (!detail || typeof detail !== 'object') return null
  const { code } = detail as { code?: unknown }
  return typeof code === 'string' ? code : null
}

/** Maps a non-2xx HTTP answer, with its parsed envelope when it has one. */
export function failureForAnswer(status: number, parsed: unknown): Failure {
  if (status === 401) return notReady()
  const code = envelopeCode(parsed)
  if (status === 403 && code === null) return notReady()
  if (code !== null) {
    const message = (parsed as { error?: { message?: unknown } }).error?.message
    return mapDaemonFailure(code, message)
  }
  if (status === 413) return { code: 'too_large', message: errorText('too_large') }
  return backendFailed()
}
