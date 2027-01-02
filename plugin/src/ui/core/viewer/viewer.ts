// One viewer: what is known of one picture, from `viewer.open` until it ends.

import type { Profile, ViewerEnd } from '../../../protocol.ts'
import type { createFrameGate } from './frame-gate.ts'

export type Ended = { viewerId: string; why: ViewerEnd; message: string }

export type ViewerState =
  | { kind: 'closed' }
  | { kind: 'connecting'; spaceId: string; stalled: boolean }
  | { kind: 'live'; spaceId: string }
  | { kind: 'ended'; spaceId: string; why: ViewerEnd; message: string }
  /** `stays`: only a person opens it again. */
  | { kind: 'failed'; spaceId: string; message: string | null; stays?: true }

export type Viewer = {
  /** Null until `viewer.open` answers. */
  id: string | null
  gate: ReturnType<typeof createFrameGate> | null
  /** The profile last asked for. */
  profile: Profile | null
  /** The profile the worker is known to hold. */
  accepted: Profile | null
  /** Profile changes not yet answered. */
  asking: number
  /** H.264 was offered, so a key frame can be asked for. */
  video: boolean
  lastSeq: number
  /** When a picture was last drawn, or the silence clock was restarted. */
  heardAt: number
  askedKey: boolean
  /** When the first frame for the player came. */
  framesAt: number | null
  /** When the player first read a picture. */
  liveAt: number | null
  /** A refused profile change is not asked again before this. */
  profileAt: number
  /** `viewer.ended` posts that came before the id was known. */
  early: Ended[]
}

export function newViewer(surface: 'panel' | 'tab'): Viewer {
  return {
    id: null,
    gate: null,
    profile: surface,
    accepted: surface,
    asking: 0,
    video: false,
    lastSeq: 0,
    heardAt: 0,
    askedKey: false,
    framesAt: null,
    liveAt: null,
    profileAt: 0,
    early: []
  }
}
