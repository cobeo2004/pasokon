import type { Lease, Space, SpaceOp, SpaceStatus } from '../../protocol.ts'
import type { ViewerState } from '../core/viewer-client.ts'

export const busyText = (_op: SpaceOp): string => ''
export const idleText = (_minutes: number | null): string => ''
export const statusText = (_status: SpaceStatus, _idleMinutes: number | null): string | null => ''
export const viewerText = (_viewer: ViewerState, _kind: 'panel' | 'tab'): string | null => ''
export const leaseText = (_lease: Lease): string => ''
export const waitsUntil = (_expiresAt: number, _locale: string): string => ''
export const pasteNotice = (_kind: 'panel' | 'tab'): string => ''
export const confirmText = (
  _what: 'stop' | 'reset' | 'delete' | 'deleteOrphan',
  _space?: Pick<Space, 'name' | 'backend'>
): { question: string; yes: string } => ({ question: '', yes: '' })
