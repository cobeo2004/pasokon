// Viewer end words, daemon-to-contract end mapping and failure answers.

import type { ErrorCode, Failure, ViewerEnd } from '../../protocol.ts'
import { errorText } from '../../ui/core/result.ts'
import type { DaemonEndWhy } from './records.ts'

export const END_MESSAGES: Record<ViewerEnd, string> = {
  displaced: errorText('viewer_elsewhere'), space_stopped: 'This computer is no longer running.',
  timed_out: 'The picture timed out.', stream_failed: 'The picture failed.',
  sidecar_lost: 'pasokon stopped answering.'
}
export const mapEnded = (why: DaemonEndWhy): ViewerEnd =>
  why === 'closing' ? 'sidecar_lost' : why === 'replaced' ? 'displaced' : why
export const problem = (code: ErrorCode): { ok: false; error: Failure } =>
  ({ ok: false, error: { code, message: errorText(code) } })
