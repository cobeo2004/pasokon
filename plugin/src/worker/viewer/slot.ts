// The one viewer: opening, replacing, ending, heartbeat, silence and key requests.

import { LIMITS, type AgentAction, type ErrorCode, type Failure, type FrameCodec, type Profile, type Result, type Space, type ViewerEnd } from '../../protocol.ts'
import { done, errorText } from '../../ui/core/result.ts'
import { TIMEOUTS, type Client } from '../daemon/client.ts'
import type { Deps } from '../deps.ts'
import type { Posts } from '../posts.ts'
import type { Connection } from '../sidecar/supervisor.ts'
import { createAgentSender, type AgentSender } from './agent.ts'
import { createFrameSender, type FrameSender } from './frames.ts'
import type { DaemonEndWhy, FrameRecord } from './records.ts'
import { openViewerStream, type ViewerStream } from './stream.ts'

export const OPEN_WAIT_MS = 20_000
const KEY_GAP_MS = 1_000
const END_MESSAGES: Record<ViewerEnd, string> = {
  displaced: errorText('viewer_elsewhere'), space_stopped: 'This computer is no longer running.',
  timed_out: 'The picture timed out.', stream_failed: 'The picture failed.',
  sidecar_lost: 'pasokon stopped answering.'
}
type OpenInput = { spaceId: string; profile: Profile; codecs: FrameCodec[]; takeOver: boolean }
type OpenContext = { panel: string; signal: AbortSignal }
type OpenAnswer = Result<{ viewerId: string }>
type Viewer = { panel: string; spaceId: string; profile: Profile; codecs: FrameCodec[]; id: string | null; seq: number; heardAt: number; stream: ViewerStream }
type Pending = { viewer: Viewer; resolve: (answer: OpenAnswer) => void; cancelTimeout: () => void; removeSignal: () => void }
type DrainItem =
  | { kind: 'frame'; record: FrameRecord }
  | { kind: 'agent'; actions: AgentAction[] }
  | { kind: 'ended'; why: DaemonEndWhy }
  | { kind: 'broken' }
  | { kind: 'closed'; hadConnection: boolean }
export type ViewerSlot = {
  open(input: OpenInput, context: OpenContext): Promise<OpenAnswer>
  heartbeat(viewerId: string | null, needKey: boolean): boolean
  close(viewerId: string): void
  matches(viewerId: string): boolean
  rememberProfile(viewerId: string, profile: Profile): void
  lost(): void
  deactivate(): void
}
type Options = { deps: Deps; client: Client; connection: () => Connection | null; spaces: () => readonly Space[]; posts: Posts }
const problem = (code: ErrorCode): { ok: false; error: Failure } => ({ ok: false, error: { code, message: errorText(code) } })
const mapEnded = (why: DaemonEndWhy): ViewerEnd => why === 'closing' ? 'sidecar_lost' : why === 'replaced' ? 'displaced' : why

export function createViewerSlot(options: Options): ViewerSlot {
  const { deps, client, connection, spaces, posts } = options
  const clock = deps.clock
  let slot: Viewer | null = null
  let pendingOpen: Pending | null = null
  let cancelSilence: (() => void) | null = null
  let drainTimer: (() => void) | null = null
  let queue: DrainItem[] = []
  let frames: FrameSender | null = null
  let agent: AgentSender | null = null
  let keyState: { viewer: Viewer; lastAt: number; inFlight: boolean } | null = null

  function drop(viewer: Viewer): Pending | null {
    if (slot === viewer) slot = null
    cancelSilence?.(); cancelSilence = null
    drainTimer?.(); drainTimer = null
    queue = []
    frames = null
    agent?.stop(); agent = null
    if (keyState?.viewer === viewer) keyState = null
    const pending = pendingOpen?.viewer === viewer ? pendingOpen : null
    if (pending) {
      pendingOpen = null
      pending.cancelTimeout()
      pending.removeSignal()
    }
    viewer.stream.abort()
    return pending
  }
  function finishOpening(viewer: Viewer, answer: OpenAnswer): void {
    if (slot === viewer) drop(viewer)?.resolve(answer)
  }
  function endViewer(viewer: Viewer, why: ViewerEnd): void {
    if (slot !== viewer) return
    const { id, panel } = viewer
    drop(viewer)?.resolve(problem('viewer_gone'))
    if (id !== null) posts.ended({ viewerId: id, why, message: END_MESSAGES[why] }, panel)
  }
  function scheduleSilence(viewer: Viewer): void {
    cancelSilence?.(); cancelSilence = null
    if (slot !== viewer || viewer.id === null) return
    const wait = Math.max(0, viewer.heardAt + LIMITS.viewerSilenceMs - clock.now())
    cancelSilence = clock.setTimer(() => {
      cancelSilence = null
      if (slot !== viewer || viewer.id === null) return
      if (viewer.heardAt + LIMITS.viewerSilenceMs > clock.now()) return scheduleSilence(viewer)
      endViewer(viewer, 'timed_out')
    }, wait)
  }
  function requestKey(viewer: Viewer): void {
    if (slot !== viewer || viewer.id === null) return
    if (keyState?.viewer !== viewer) keyState = { viewer, lastAt: -Infinity, inFlight: false }
    const state = keyState!
    if (state.inFlight) return
    const now = clock.now()
    if (now - state.lastAt < KEY_GAP_MS) return
    state.lastAt = now
    state.inFlight = true
    try {
      void client.post(`/viewers/${encodeURIComponent(viewer.id)}/key`, {}, TIMEOUTS.rest)
        .then(() => {}, () => {})
        .then(() => { if (keyState === state) state.inFlight = false })
    } catch {
      state.inFlight = false
    }
  }
  function enqueue(viewer: Viewer, item: DrainItem): void {
    if (slot !== viewer) return
    queue.push(item)
    if (drainTimer) return
    drainTimer = clock.setTimer(() => { drainTimer = null; drain(viewer) }, 0)
  }
  function drain(viewer: Viewer): void {
    if (slot !== viewer) return
    const items = queue
    queue = []
    for (const item of items) {
      if (slot !== viewer) return
      if (item.kind === 'frame') {
        if (viewer.id === null || frames === null) return
        frames.send(item.record)
        viewer.seq = frames.seq()
      } else if (item.kind === 'agent') {
        if (viewer.id === null || agent === null) return
        agent.push(item.actions)
      } else if (item.kind === 'ended') return endViewer(viewer, mapEnded(item.why))
      else if (item.kind === 'broken') return endViewer(viewer, 'stream_failed')
      else return endViewer(viewer, item.hadConnection ? 'stream_failed' : 'sidecar_lost')
    }
  }
  function opened(viewer: Viewer, viewerId: string): void {
    if (slot !== viewer || viewer.id !== null) return
    viewer.id = viewerId
    viewer.heardAt = clock.now()
    const pending = pendingOpen?.viewer === viewer ? pendingOpen : null
    if (pending) {
      pendingOpen = null
      pending.cancelTimeout()
      pending.removeSignal()
      pending.resolve(done({ viewerId }))
    }
    frames = createFrameSender({
      viewerId, panel: viewer.panel, startSeq: viewer.seq, posts, askKey: () => requestKey(viewer)
    })
    agent = createAgentSender({ viewerId, panel: viewer.panel, posts, clock })
    scheduleSilence(viewer)
  }

  function open(input: OpenInput, context: OpenContext): Promise<OpenAnswer> {
    if (!client.ready()) return Promise.resolve(problem('not_ready'))
    const space = spaces().find((candidate) => candidate.id === input.spaceId)
    if (!space) return Promise.resolve(problem('space_not_found'))
    if (space.status.kind !== 'running') return Promise.resolve(problem('space_not_running'))
    const old = slot
    const silent = old !== null && old.id !== null && clock.now() - old.heardAt >= LIMITS.viewerSilenceMs
    if (old && old.panel !== context.panel && !silent && !input.takeOver) {
      return Promise.resolve(problem('viewer_elsewhere'))
    }
    if (old) {
      if (old.id === null) finishOpening(old, problem('viewer_gone'))
      else if (old.panel !== context.panel) endViewer(old, silent ? 'timed_out' : 'displaced')
      else drop(old)
    }
    let resolveOpen!: (answer: OpenAnswer) => void
    const result = new Promise<OpenAnswer>((resolve) => { resolveOpen = resolve })
    let placeholderAborted = false
    let realAbort: (() => void) | null = null
    const viewer: Viewer = {
      panel: context.panel, spaceId: input.spaceId, profile: input.profile, codecs: [...input.codecs],
      id: null, seq: 0, heardAt: clock.now(),
      stream: { abort() { placeholderAborted = true; realAbort?.() } }
    }
    slot = viewer
    const pending: Pending = { viewer, resolve: resolveOpen, cancelTimeout: () => {}, removeSignal: () => {} }
    pendingOpen = pending
    pending.cancelTimeout = clock.setTimer(() => {
      if (slot === viewer && viewer.id === null) finishOpening(viewer, problem('backend_failed'))
    }, OPEN_WAIT_MS)
    const signal = context.signal
    const onAbort = (): void => {
      if (slot === viewer && viewer.id === null) finishOpening(viewer, problem('viewer_gone'))
    }
    if (signal && !signal.aborted) {
      signal.addEventListener('abort', onAbort)
      pending.removeSignal = () => signal.removeEventListener('abort', onAbort)
    }
    const conn = connection()
    if (!conn) {
      finishOpening(viewer, problem('not_ready'))
      return result
    }
    try {
      const stream = openViewerStream({
        deps, connection: conn, spaceId: input.spaceId, profile: input.profile, codecs: input.codecs,
        handlers: {
          onRefused: (failure) => {
            if (slot === viewer) finishOpening(viewer, { ok: false, error: failure })
          },
          onOpened: (viewerId) => { if (slot === viewer) opened(viewer, viewerId) },
          onFrame: (record) => { if (slot === viewer) enqueue(viewer, { kind: 'frame', record }) },
          onAgent: (actions) => { if (slot === viewer) enqueue(viewer, { kind: 'agent', actions }) },
          onEnded: (why) => { if (slot === viewer && viewer.id !== null) enqueue(viewer, { kind: 'ended', why }) },
          onBroken: () => {
            if (slot !== viewer) return
            if (viewer.id === null) finishOpening(viewer, problem('backend_failed'))
            else enqueue(viewer, { kind: 'broken' })
          },
          onClosed: () => {
            if (slot !== viewer) return
            if (viewer.id === null) finishOpening(viewer, problem(client.ready() ? 'backend_failed' : 'not_ready'))
            else enqueue(viewer, { kind: 'closed', hadConnection: client.ready() })
          }
        }
      })
      realAbort = stream.abort
      if (placeholderAborted) stream.abort()
    } catch {
      finishOpening(viewer, problem('backend_failed'))
    }
    if (signal?.aborted && slot === viewer && viewer.id === null) onAbort()
    return result
  }

  return {
    open,
    heartbeat(viewerId, needKey) {
      const viewer = slot
      if (!viewer || viewer.id === null || viewerId === null || viewer.id !== viewerId) return false
      viewer.heardAt = clock.now()
      scheduleSilence(viewer)
      if (needKey) requestKey(viewer)
      return true
    },
    close(viewerId) {
      const viewer = slot
      if (viewer && viewer.id !== null && viewer.id === viewerId) drop(viewer)
    },
    matches: (viewerId) => slot !== null && slot.id !== null && slot.id === viewerId,
    rememberProfile(viewerId, profile) {
      if (slot && slot.id === viewerId) slot.profile = profile
    },
    lost() {
      const viewer = slot
      if (!viewer) return
      if (viewer.id === null) finishOpening(viewer, problem('not_ready'))
      else endViewer(viewer, 'sidecar_lost')
    },
    deactivate() {
      const viewer = slot
      if (viewer) drop(viewer)?.resolve(problem('viewer_gone'))
    }
  }
}
