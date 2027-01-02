// How handlers and the UI build and explain the contract's results.
import type { ErrorCode, Result } from '../../protocol.ts'

export function done<T>(value: T): Result<T> {
  return { ok: true, value }
}

export function fail<T = never>(code: ErrorCode, message: string): Result<T> {
  return { ok: false, error: { code, message } }
}

// A Record, so a code without a sentence fails tsc.
const TEXT: Record<ErrorCode, string> = {
  not_ready: "pasokon isn't ready yet.",
  space_not_found: 'This computer no longer exists.',
  space_not_running: "This computer isn't running.",
  space_busy: 'Something else is already running on this computer.',
  space_limit_reached: 'Too many computers are already running.',
  not_enough_memory: "There isn't enough memory to start this computer.",
  stale_lease: 'Control of this computer has changed.',
  viewer_gone: 'The picture was closed.',
  viewer_elsewhere: 'The picture is showing in another view.',
  no_local_workspace: 'Open a workspace on this computer first.',
  not_supported: "This computer can't do that.",
  invalid_input: "pasokon couldn't understand that request.",
  too_large: 'That is too large to send.',
  backend_failed: 'Something went wrong with this computer.',
  sync_too_large: 'The project is too large to sync.',
  sync_failed: "The project couldn't be synced.",
  setup_failed: 'The project setup failed.',
  server_failed: "The project's server didn't start.",
  manifest_invalid: 'The project manifest is not valid.',
  human_in_control: "You're in control: hand back first.",
  port_blocked: 'That port is in use or not allowed.',
  not_from_page: 'Press it again in Pasokon.',
  approval_ended: 'That question has ended.',
  credential_not_found: "That credential isn't there any more.",
  credential_name_taken: 'Another credential already has that name.',
  credential_approval_denied: "You didn't allow that credential.",
  credential_approval_timeout: "Nobody answered in time, so the credential wasn't used.",
  origin_mismatch: "That credential isn't allowed on that address.",
  draft_gone: 'Try again in a moment.'
}

export function errorText(code: ErrorCode): string {
  return TEXT[code]
}

/** A request that answers a failure instead of throwing, so each part has one way to hear of one. */
export const answered = <T>(answer: Promise<Result<T>>): Promise<Result<T>> =>
  answer.catch(() => fail<T>('backend_failed', errorText('backend_failed')))
