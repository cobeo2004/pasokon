// The one viewer that is open, the streams it can be sent and the sending of their pictures.

import type { OrcaWorkerApi } from 'orca/worker'
import { LIMITS, PROFILES, type AgentAction, type Frame, type FrameCodec, type Profile, type ViewerEnd } from '../../src/protocol.ts'
import { CLIP_SIZE, clipFrames, STILL_JPEG_BASE64, STILL_SIZE } from '../media/clip.ts'
import { recordedFrames, RECORDING_MS, RECORDING_SIZE } from '../media/recording.ts'
import type { State, Time } from './state.ts'

const VIDEO_MS = 1000 / 12
const STILL_MS = 1000 / PROFILES.idle.maxFps
const ENDED: Record<ViewerEnd, string> = {
  displaced: 'Live in the full tab.',
  space_stopped: 'This computer is no longer running.',
  timed_out: 'The picture timed out.',
  stream_failed: 'The picture failed.',
  sidecar_lost: 'pasokon stopped answering.'
}

/** An action as a test or a shot names it: the worker numbers and times it. */
export type Told = Omit<AgentAction, 'seq' | 'at'>

export type Viewer = {
  id: string
  spaceId: string
  panel: string
  profile: Profile
  codecs: FrameCodec[]
  epoch: number
  seq: number
  /** The stream's picture to send next; 0 is its key frame. */
  next: number
  heardAt: number
}

type Stream = {
  codec: FrameCodec
  size: { width: number; height: number }
  pictures: { data: string; key: boolean }[]
  ms: number
  /** Each start from the key frame is a new epoch, the loop included. */
  epochPerStart: boolean
}

export function createStreams(orca: OrcaWorkerApi, time: Time, state: State) {
  const recording = recordedFrames()
  const streams = {
    panel: {
      codec: 'h264',
      size: RECORDING_SIZE,
      pictures: recording,
      ms: RECORDING_MS / recording.length,
      epochPerStart: true
    },
    tab: { codec: 'h264', size: CLIP_SIZE, pictures: clipFrames(), ms: VIDEO_MS, epochPerStart: false },
    still: {
      codec: 'jpeg',
      size: STILL_SIZE,
      pictures: [{ data: STILL_JPEG_BASE64, key: true }],
      ms: STILL_MS,
      epochPerStart: false
    }
  } satisfies Record<string, Stream>
  let viewer: Viewer | null = null
  let cancel: (() => void) | null = null
  let stalled = false
  /** The `seq` of the last action told to the viewer there is. */
  let told = 0

  function stop(): void {
    cancel?.()
    cancel = null
    viewer = null
  }

  function end(why: ViewerEnd): void {
    if (!viewer) return
    orca.panels.post('viewer.ended', { viewerId: viewer.id, why, message: ENDED[why] }, { panel: viewer.panel })
    stop()
  }

  const streamFor = (v: Viewer): Stream =>
    v.profile === 'idle' || !v.codecs.includes('h264') ? streams.still : streams[v.profile]

  /** Back to the key frame. */
  function rewind(v: Viewer, newEpoch = streamFor(v).epochPerStart): void {
    v.next = 0
    if (newEpoch) v.epoch++
  }

  function schedule(ms: number): void {
    cancel?.()
    cancel = time.setTimer(send, ms)
  }

  function send(): void {
    if (!viewer) return
    const stream = streamFor(viewer)
    // A worker that has stopped answering posts nothing, not even that the viewer ended.
    if (state.offline) return schedule(stream.ms)
    if (time.now() - viewer.heardAt > LIMITS.viewerSilenceMs) return end('timed_out')
    if (stalled) return schedule(stream.ms)
    const picture = stream.pictures[viewer.next]!
    viewer.seq++
    const frame: Frame = {
      viewerId: viewer.id,
      epoch: viewer.epoch,
      seq: viewer.seq,
      codec: stream.codec,
      key: picture.key,
      ...stream.size,
      timestampUs: Math.round(viewer.seq * VIDEO_MS * 1000),
      data: picture.data
    }
    orca.panels.post('viewer.frame', frame, { panel: viewer.panel })
    viewer.next++
    if (viewer.next === stream.pictures.length) rewind(viewer)
    schedule(stream.ms)
  }

  return {
    current: () => viewer,
    open(next: Viewer): void {
      viewer = next
      told = 0
      schedule(VIDEO_MS)
    },
    stop,
    end,
    /** Ends the viewer when its Space is no longer there to watch. */
    watchable(): void {
      if (viewer && state.find(viewer.spaceId)?.status.kind !== 'running') end('space_stopped')
    },
    setProfile(profile: Profile): void {
      if (!viewer) return
      const before = streamFor(viewer)
      viewer.profile = profile
      if (streamFor(viewer) !== before) {
        // The encoder restarts at another size, so a new epoch from a key frame.
        rewind(viewer, true)
        schedule(VIDEO_MS)
      }
    },
    /** A heartbeat for the viewer there is. */
    heard(needKey: boolean): void {
      if (!viewer) return
      viewer.heardAt = time.now()
      if (needKey) rewind(viewer)
    },
    stall(on: boolean): void {
      stalled = on
      // What comes after a stall starts from a key frame, as a restarted encoder would.
      if (!stalled && viewer) rewind(viewer, true)
    },
    /** No longer stalled, and the stream goes on from where it is. */
    unstall(): void {
      stalled = false
    },
    /** Tells the watching surface what the agent does, each action `apartMs` after the one before. */
    agent(actions: Told[], apartMs = 0): void {
      // A worker that has stopped answering posts nothing, this included.
      if (!viewer || state.offline) return
      const now = time.now()
      const numbered: AgentAction[] = actions.map((action, i) => ({ ...action, seq: ++told, at: now + i * apartMs }))
      orca.panels.post('viewer.agent', { viewerId: viewer.id, actions: numbered }, { panel: viewer.panel })
    },
    skipSeq(): void {
      if (viewer) viewer.seq++
    },
    newEpoch(): void {
      if (viewer) rewind(viewer, true)
    }
  }
}

export type Streams = ReturnType<typeof createStreams>
