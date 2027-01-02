// One surface's viewer: opening, heartbeats, and getting a lost picture back (ui-plan section 4).
// The surface feeds in what the worker posts and what the person does.

import type { Frame, FrameCodec, Snapshot, Space, ViewerEnd } from '../../../protocol.ts'
import { createElsewhere } from './elsewhere.ts'
import { createEnds } from './ends.ts'
import { createFailures } from './failures.ts'
import { createHeartbeat } from './heartbeat.ts'
import { createOpenTry } from './open.ts'
import { createProfile, HIDDEN_MS } from './profile.ts'
import { createReopen } from './reopen.ts'
import { createSilenceWatch } from './silence.ts'
import { newViewer, type Viewer } from './viewer.ts'
import type { Request } from '../state/store.ts'

/** How long after a person's press a retry still takes over: later, they may have moved on. */
const ASK_LASTS_MS = 2_000

export type ViewerState =
  | { kind: 'closed' }
  | { kind: 'connecting'; spaceId: string; stalled: boolean }
  | { kind: 'live'; spaceId: string }
  | { kind: 'ended'; spaceId: string; why: ViewerEnd; message: string }
  | { kind: 'failed'; spaceId: string; message: string | null }

export function createViewerClient({ request, now, setTimer, surface, codecs, onFrame, onState, onRev, onUnanswered }: {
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
  const failures = createFailures(now)
  /** When a person last asked for the picture. */
  let pressedAt = -Infinity
  let hiddenAt: number | null = null
  let snapshot: Snapshot | null = null
  let lease = ''
  /** The one wait for another try: after a rate limit, or after a refusal. */
  let cancelRetry: (() => void) | undefined
  let cancelHidden: (() => void) | undefined

  const viewed = () => snapshot?.spaces.find((space) => space.id === spaceId)
  const leaseKey = () => {
    const held = viewed()?.lease
    return held ? `${held.owner}:${held.epoch}` : ''
  }
  /** When the agent last acted on that computer; 0 for not at all. */
  const actedAt = (space: Space | undefined) => (space?.lease.owner === 'agent' && space.lease.agent?.lastActionAt) || 0
  const current = () => viewer
  const hidden = () => hiddenAt !== null
  const retryIn = (run: () => void, ms: number) => void (cancelRetry = setTimer(run, ms))
  const silence = createSilenceWatch({
    now, setTimer, current, hidden,
    askKey: () => void heartbeat.beat(true),
    onSilent: () => failure(null)
  })
  const profile = createProfile({
    request, now, surface, current, viewed,
    hiddenAt: () => hiddenAt,
    onAccepted: (mine) => {
      silence.restart(mine)
      silence.watch()
    }
  })
  const reopen = createReopen({
    now, viewed, hidden, retryIn,
    latest: () => snapshot,
    open: () => void connect(false),
    cancelRetry: () => cancelRetry?.()
  })
  const ends = createEnds({ current, drop, spaceId: () => spaceId, setState, failure, reopen })
  const elsewhere = createElsewhere({
    now, setTimer, hidden, viewed,
    latest: () => snapshot,
    // A try for a picture that is elsewhere takes nothing over, and shows nothing until it has a viewer.
    ask: () => void tryOpen((viewer = newViewer(surface)), false, false, true)
  })
  const tryOpen = createOpenTry({
    request, now, codecs, current, drop, setState, failure, ended: ends.ended, retryIn,
    spaceId: () => spaceId,
    rev: () => snapshot?.rev,
    wanted: profile.wanted,
    close: closeOnWorker,
    refused: reopen.refused,
    rerun: reopen.rerun,
    again: (takeOver, stalled) => void connect(stillAsked(takeOver), stalled),
    quiet: {
      came: () => (failures.forget(), setState({ kind: 'connecting', spaceId, stalled: false })),
      none: () => (drop(false), elsewhere.answered())
    },
    watch: silence.watch,
    sync: profile.sync
  })

  function setState(next: ViewerState): void {
    state = next
    elsewhere.follow(next)
    onState(next)
  }

  function closeOnWorker(viewerId: string): void {
    request('viewer.close', { viewerId }).catch(() => {}) // a viewer we miss times out by itself
  }

  /** Forgets the current viewer. `tell` is false when the worker has ended it already. */
  function drop(tell = true): void {
    silence.stop()
    cancelRetry?.()
    const id = viewer?.id
    viewer = null
    if (tell && id) closeOnWorker(id)
  }

  /** What a retry asks of an open: its take-over, while the person's press still holds. */
  const stillAsked = (takeOver: boolean) => takeOver && now() - pressedAt <= ASK_LASTS_MS

  /**
   * No picture to be had. The first time reopens at once; the second in a row stays. `takeOver` is
   * what a person asked of an open that never gave a viewer, so one quick error does not lose it.
   */
  function failure(message: string | null, takeOver = false): void {
    drop()
    if (failures.count()) setState({ kind: 'failed', spaceId, message })
    else void connect(stillAsked(takeOver), true)
  }

  /** `takeOver` is true only when a person asked: nothing we do by ourselves takes the picture back. */
  async function connect(takeOver: boolean, stalled = false): Promise<void> {
    drop()
    reopen.forget()
    const mine = newViewer(surface)
    viewer = mine
    setState({ kind: 'connecting', spaceId, stalled })
    await tryOpen(mine, takeOver, stalled)
  }

  const heartbeat = createHeartbeat({ request, now, setTimer, current, onRev, onUnanswered, onGone: ends.gone, onTick: profile.sync })

  function close(): void {
    reopen.forget()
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
      failures.forget()
      reopen.forgetGone()
      profile.used()
      if (takeOver) pressedAt = askedAt
      lease = leaseKey()
      void connect(stillAsked(takeOver))
    },
    close,
    dispose(): void {
      close()
      heartbeat.stop()
      cancelHidden?.()
    },
    /** A `viewer.frame` post. */
    frame(next: Frame): void {
      const mine = viewer
      if (!mine?.gate || mine.id !== next.viewerId) return
      mine.lastSeq = next.seq
      const { draw, needKey } = mine.gate.accept(next)
      if (needKey) void heartbeat.beat(true)
      if (!draw) return
      // Frames that draw nothing are silence too, or deltas with no key frame would wait for ever.
      silence.restart(mine)
      if (failures.unread(mine)) return failure(null)
      onFrame(next)
    },
    /** The player has read a picture of the current viewer, painted or not. */
    decoded: () => void (viewer && failures.decoded(viewer)),
    /** A picture of the current viewer is on the canvas: only now is there something to look at. */
    painted(): void {
      if (viewer?.id && state.kind === 'connecting') setState({ kind: 'live', spaceId })
    },
    /** A `viewer.ended` post. */
    ended: ends.ended,
    onSnapshot(next: Snapshot): void {
      const before = viewed()
      snapshot = next
      elsewhere.seen()
      const key = leaseKey()
      // The agent acting is use, as a changed lease is. A first look at its computer shows no act.
      if (key !== lease || (before && actedAt(viewed()) > actedAt(before))) profile.used()
      lease = key
      profile.sync()
      reopen.rerun()
    },
    setVisible(visible: boolean): void {
      if (visible === (hiddenAt === null)) return
      cancelHidden?.()
      if (!visible) {
        hiddenAt = now()
        silence.stop() // a hidden frame may get nothing for a while, and that is fine
        cancelHidden = setTimer(profile.sync, HIDDEN_MS)
        return
      }
      hiddenAt = null
      if (viewer) (silence.restart(viewer), failures.restart(viewer))
      profile.sync()
      silence.watch()
      reopen.visible()
      elsewhere.visible()
    },
    /** A pointer or key event on this surface. */
    activity(): void {
      profile.used()
      profile.sync()
    },
    /**
     * The worker answers again after contact was lost: the failures counted meanwhile are forgotten,
     * and a picture given up on is opened again. A refused one still waits for the Snapshot.
     */
    contactBack(): void {
      failures.forget()
      reopen.forgetGone()
      if (state.kind === 'failed' && !reopen.waiting()) void connect(false)
    },
    /** The player lost its place. */
    needKey(): void {
      if (viewer?.gate?.requestKey()) void heartbeat.beat(true)
    }
  }
}
