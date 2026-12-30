// One surface's viewer: opening, heartbeats, and getting a lost picture back (ui-plan section 4).
// The surface feeds in what the worker posts and what the person does.

import {
  LIMITS,
  type ErrorCode,
  type Frame,
  type FrameCodec,
  type Profile,
  type Snapshot,
  type ViewerEnd
} from '../../../protocol.ts'
import { createFrameGate } from './frame-gate.ts'
import type { Request } from '../state/store.ts'

const ASK_KEY_MS = 5_000
const SILENT_MS = 10_000
const LASTED_MS = 10_000
const GONE_AGAIN_MS = 30_000
const HIDDEN_MS = 2_000
const LEFT_ALONE_MS = 5 * 60_000
const PROFILE_AGAIN_MS = 2_000
const REFUSED_AGAIN_MS = 2_000
/** Answers to `viewer.open` that only a change to the Space can mend. */
const NOT_UP: readonly ErrorCode[] = ['space_not_running', 'space_busy', 'not_ready']
const RETRY_MS = 1_000 // used when a rate_limited error names no wait
/** How long after a person's press a retry still takes over: later, they may have moved on. */
const ASK_LASTS_MS = 2_000

export type ViewerState =
  | { kind: 'closed' }
  | { kind: 'connecting'; spaceId: string; stalled: boolean }
  | { kind: 'live'; spaceId: string }
  | { kind: 'ended'; spaceId: string; why: ViewerEnd; message: string }
  | { kind: 'failed'; spaceId: string; message: string | null }

type Ended = { viewerId: string; why: ViewerEnd; message: string }

type Viewer = {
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
  /** When the first picture was drawn. */
  liveAt: number | null
  /** A refused profile change is not asked again before this. */
  profileAt: number
  /** `viewer.ended` posts that came before the id was known. */
  early: Ended[]
}

export function createViewerClient({
  request,
  now,
  setTimer,
  surface,
  codecs,
  onFrame,
  onState,
  onRev,
  onUnanswered
}: {
  request: Request
  now: () => number
  setTimer: (run: () => void, ms: number) => () => void
  surface: 'panel' | 'tab'
  /** `player.codecs`. */
  codecs: () => Promise<FrameCodec[]>
  onFrame: (frame: Frame) => void
  onState: (state: ViewerState) => void
  /** For `store.noteRev`. */
  onRev: (rev: number, sentAt: number) => void
  /** Two heartbeats in a row got no answer, or more: the worker may have stopped. */
  onUnanswered: () => void
}) {
  let state: ViewerState = { kind: 'closed' }
  let spaceId = ''
  let viewer: Viewer | null = null
  let failures = 0
  /** Heartbeats in a row that failed or timed out. */
  let unanswered = 0
  let goneReopenAt = -Infinity
  /** A reopen that waits: to be visible, or for a Snapshot other than `rev` with the Space running. */
  let waitingFor: 'visible' | 'gone' | { rev: number | undefined; refused?: boolean } | null = null
  let refusedReopenAt = -Infinity
  /** When a person last asked for the picture. */
  let pressedAt = -Infinity
  let hiddenAt: number | null = null
  let usedAt = now()
  let snapshot: Snapshot | null = null
  let lease = ''
  let disposed = false
  let cancelBeat: (() => void) | undefined
  let cancelWatch: (() => void) | undefined
  let cancelRetry: (() => void) | undefined
  let cancelHidden: (() => void) | undefined

  const viewed = () => snapshot?.spaces.find((space) => space.id === spaceId)
  const leaseKey = () => {
    const held = viewed()?.lease
    return held ? `${held.owner}:${held.epoch}` : ''
  }

  function setState(next: ViewerState): void {
    state = next
    onState(next)
  }

  function closeOnWorker(viewerId: string): void {
    request('viewer.close', { viewerId }).catch(() => {}) // a viewer we miss times out by itself
  }

  /** Forgets the current viewer. `tell` is false when the worker has ended it already. */
  function drop(tell = true): void {
    cancelWatch?.()
    cancelRetry?.()
    const id = viewer?.id
    viewer = null
    if (tell && id) closeOnWorker(id)
  }

  function profile(): Profile {
    const hidden = hiddenAt !== null && now() - hiddenAt >= HIDDEN_MS
    const leftAlone = surface === 'panel' && viewed()?.lease.owner !== 'human' && now() - usedAt >= LEFT_ALONE_MS
    return hidden || leftAlone ? 'idle' : surface
  }

  function syncProfile(): void {
    const mine = viewer
    if (!mine?.id) return
    const want = profile()
    if (want === mine.profile || now() < mine.profileAt) return
    mine.profile = want
    mine.asking++
    const refused = () => {
      mine.asking--
      if (mine.profile !== want && mine.asking > 0) return
      mine.profile = mine.accepted // so a later tick tries again
      mine.profileAt = now() + PROFILE_AGAIN_MS
    }
    request('viewer.setProfile', { viewerId: mine.id, profile: want }).then((answer) => {
      if (!answer.ok) return refused()
      mine.asking--
      mine.accepted = want
      // With nothing else on its way the worker holds this, whatever was asked since and refused.
      if (mine.asking === 0) mine.profile = want
      if (viewer !== mine) return
      // The encoder restarts at another size, so the picture gets its full time again. A refusal
      // must not do this, or refusals would hide a dead picture for ever.
      mine.heardAt = now()
      mine.askedKey = false
      watch()
    }, () => {
      mine.accepted = null // it may have been done: ask again whatever is wanted
      refused()
    })
  }

  /** Runs when the silence reaches its next mark. Drawn frames only move `heardAt`. */
  function watch(): void {
    cancelWatch?.()
    const mine = viewer
    if (!mine?.id || hiddenAt !== null) return
    const quiet = now() - mine.heardAt
    if (quiet >= SILENT_MS) return failure(null)
    const mayAsk = mine.video && mine.profile !== 'idle' && !mine.askedKey
    if (mayAsk && quiet >= ASK_KEY_MS) {
      mine.askedKey = true
      void beat(true)
      return watch()
    }
    cancelWatch = setTimer(watch, (mayAsk ? ASK_KEY_MS : SILENT_MS) - quiet)
  }

  /** What a retry asks of an open: its take-over, while the person's press still holds. */
  const stillAsked = (takeOver: boolean) => takeOver && now() - pressedAt <= ASK_LASTS_MS

  /**
   * No picture to be had. The first time reopens at once; the second in a row stays. `takeOver` is
   * what a person asked of an open that never gave a viewer, so one quick error does not lose it.
   */
  function failure(message: string | null, takeOver = false): void {
    drop()
    if (++failures >= 2) setState({ kind: 'failed', spaceId, message })
    else void connect(stillAsked(takeOver), true)
  }

  /** `takeOver` is true only when a person asked: nothing we do by ourselves takes the picture back. */
  async function connect(takeOver: boolean, stalled = false): Promise<void> {
    drop()
    waitingFor = null
    const mine: Viewer = {
      id: null,
      gate: null,
      profile: surface,
      accepted: surface,
      asking: 0,
      video: false,
      lastSeq: 0,
      heardAt: 0,
      askedKey: false,
      liveAt: null,
      profileAt: 0,
      early: []
    }
    viewer = mine
    setState({ kind: 'connecting', spaceId, stalled })
    try {
      const offered = await codecs()
      if (viewer !== mine) return
      mine.video = offered.includes('h264')
      mine.profile = mine.accepted = profile()
      // A Snapshot that lands while this is in flight is news about a refusal.
      const sentRev = snapshot?.rev
      const answer = await request('viewer.open', { spaceId, profile: mine.profile, codecs: offered, takeOver })
      // Closed or replaced while it was opening.
      if (viewer !== mine) return answer.ok ? closeOnWorker(answer.value.viewerId) : undefined
      if (!answer.ok) {
        if (answer.error.code === 'viewer_elsewhere') {
          // Not a failure: a person put the picture elsewhere, and only a person brings it here.
          drop(false)
          return setState({ kind: 'ended', spaceId, why: 'displaced', message: answer.error.message })
        }
        // Replaced, so another surface may have the picture by now: that retry does not take over.
        const asAsked = takeOver && answer.error.code !== 'viewer_gone'
        if (!NOT_UP.includes(answer.error.code)) return failure(answer.error.message, asAsked)
        drop(false)
        waitingFor = { rev: sentRev, refused: true }
        setState({ kind: 'failed', spaceId, message: answer.error.message })
        return rerun()
      }
      const { viewerId } = answer.value
      mine.id = viewerId
      mine.gate = createFrameGate({ viewerId, now })
      mine.heardAt = now()
      const over = mine.early.find((event) => event.viewerId === viewerId)
      if (over) return ended(over)
      watch()
      syncProfile()
    } catch (error) {
      if (viewer !== mine) return
      const { code, retryAfterMs } = error as { code?: string; retryAfterMs?: number }
      if (code !== 'rate_limited') return failure(null, takeOver && mine.id === null)
      cancelRetry = setTimer(() => void connect(stillAsked(takeOver), stalled), retryAfterMs ?? RETRY_MS)
    }
  }

  function ended(event: Ended): void {
    const mine = viewer
    if (!mine) return
    if (mine.id === null) return void mine.early.push(event)
    if (mine.id !== event.viewerId) return
    drop(false)
    if (event.why === 'stream_failed') return failure(event.message)
    setState({ kind: 'ended', spaceId, why: event.why, message: event.message })
    if (event.why === 'timed_out') {
      if (hiddenAt === null) void connect(false)
      else waitingFor = 'visible'
    }
    if (event.why === 'space_stopped' || event.why === 'sidecar_lost') waitingFor = { rev: snapshot?.rev }
    // `displaced` waits for the person.
  }

  /** Reopens if the Snapshot held is news and says the Space can be watched. */
  function rerun(): void {
    if (typeof waitingFor !== 'object' || waitingFor === null || !snapshot) return
    const up = snapshot.health.state === 'ok' && viewed()?.status.kind === 'running'
    if (!up || snapshot.rev === waitingFor.rev) return
    if (waitingFor.refused) {
      // A rev that rises fast must not turn into a loop of opens.
      const wait = refusedReopenAt + REFUSED_AGAIN_MS - now()
      cancelRetry?.()
      if (wait > 0) {
        cancelRetry = setTimer(rerun, wait)
        return
      }
      refusedReopenAt = now()
    }
    void connect(false)
  }

  function reopenAfterGone(): void {
    goneReopenAt = now()
    void connect(false)
  }

  /** The worker no longer knows the viewer and never said why: it may have restarted. */
  function gone(): void {
    drop(false)
    if (now() - goneReopenAt < GONE_AGAIN_MS) return setState({ kind: 'failed', spaceId, message: null })
    setState({ kind: 'ended', spaceId, why: 'timed_out', message: '' })
    if (hiddenAt === null) reopenAfterGone()
    else waitingFor = 'gone'
  }

  async function beat(needKey = false): Promise<void> {
    const viewerId = viewer?.id ?? null
    const lastSeq = viewerId ? viewer!.lastSeq : 0
    const sentAt = now()
    try {
      const answer = await request('viewer.heartbeat', { viewerId, lastSeq, needKey })
      if (disposed) return
      unanswered = 0
      onRev(answer.rev, sentAt)
      if (answer.viewer === 'gone' && viewerId && viewer?.id === viewerId) gone()
    } catch (error) {
      // A rate limit says nothing about the worker, so it neither counts nor starts the count again.
      if (disposed || (error as { code?: string }).code === 'rate_limited') return
      if (++unanswered >= 2) onUnanswered()
    }
  }

  function tick(): void {
    void beat()
    syncProfile()
    cancelBeat = setTimer(tick, LIMITS.heartbeatMs)
  }
  cancelBeat = setTimer(tick, LIMITS.heartbeatMs)

  function close(): void {
    waitingFor = null
    drop()
    if (state.kind !== 'closed') setState({ kind: 'closed' })
  }

  return {
    get state() {
      return state
    },
    get viewerId() {
      return viewer?.id ?? null
    },
    /**
     * Also Try again and Show here: the failures counted so far are forgotten. `takeOver` says a person
     * asked, which ends a picture showing elsewhere, and `askedAt` when, if not just now.
     */
    open(id: string, takeOver: boolean, askedAt = now()): void {
      spaceId = id
      failures = 0
      goneReopenAt = -Infinity
      usedAt = now()
      if (takeOver) pressedAt = askedAt
      lease = leaseKey()
      void connect(stillAsked(takeOver))
    },
    close,
    dispose(): void {
      close()
      disposed = true
      cancelBeat?.()
      cancelHidden?.()
    },
    /** A `viewer.frame` post. */
    frame(next: Frame): void {
      const mine = viewer
      if (!mine?.gate || mine.id !== next.viewerId) return
      mine.lastSeq = next.seq
      const { draw, needKey } = mine.gate.accept(next)
      if (needKey) void beat(true)
      if (!draw) return
      // Frames that draw nothing are silence too, or deltas with no key frame would wait for ever.
      mine.heardAt = now()
      mine.askedKey = false
      mine.liveAt ??= now()
      // Only a picture that lasted starts the count again, or one that dies at once reopens for ever.
      if (now() - mine.liveAt >= LASTED_MS) failures = 0
      if (state.kind !== 'live') setState({ kind: 'live', spaceId })
      onFrame(next)
    },
    /** A `viewer.ended` post. */
    ended,
    onSnapshot(next: Snapshot): void {
      snapshot = next
      const key = leaseKey()
      if (key !== lease) {
        lease = key
        usedAt = now()
      }
      syncProfile()
      rerun()
    },
    setVisible(visible: boolean): void {
      if (visible === (hiddenAt === null)) return
      cancelHidden?.()
      if (!visible) {
        hiddenAt = now()
        cancelWatch?.() // a hidden frame may get nothing for a while, and that is fine
        cancelHidden = setTimer(syncProfile, HIDDEN_MS)
        return
      }
      hiddenAt = null
      if (viewer) {
        viewer.heardAt = now()
        viewer.askedKey = false
      }
      syncProfile()
      watch()
      if (waitingFor === 'gone') reopenAfterGone()
      else if (waitingFor === 'visible') void connect(false)
    },
    /** A pointer or key event on this surface. */
    activity(): void {
      usedAt = now()
      syncProfile()
    },
    /**
     * The worker answers again after contact was lost: the failures counted meanwhile are forgotten,
     * and a picture given up on is opened again. A refused one still waits for the Snapshot.
     */
    contactBack(): void {
      failures = 0
      goneReopenAt = -Infinity
      if (state.kind === 'failed' && waitingFor === null) void connect(false)
    },
    /** The player lost its place. */
    needKey(): void {
      if (viewer?.gate?.requestKey()) void beat(true)
    }
  }
}
