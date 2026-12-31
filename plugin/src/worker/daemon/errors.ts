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
  'backend_failed'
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
  if (name === 'human_in_control') return { code: 'space_busy', message: said ?? errorText('space_busy') }
  if (name === 'daemon_not_running' || name === 'version_mismatch') return notReady()
  return backendFailed()
}

/** Maps a non-2xx HTTP answer, with its parsed envelope when it has one. */
export function failureForAnswer(status: number, parsed: unknown): Failure {
  if (status === 401 || status === 403) return notReady()
  if (parsed && typeof parsed === 'object' && 'error' in parsed) {
    const detail = (parsed as { error?: unknown }).error
    if (detail && typeof detail === 'object') {
      const { code, message } = detail as { code?: unknown; message?: unknown }
      if (typeof code === 'string') return mapDaemonFailure(code, message)
    }
  }
  if (status === 413) return { code: 'too_large', message: errorText('too_large') }
  return backendFailed()
}
