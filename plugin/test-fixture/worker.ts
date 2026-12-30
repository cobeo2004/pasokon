// Stands in for pasokon's worker: answers the contract from a named scenario and streams looping
// video, the recording to a panel and the generated clip to a tab. It never ships. It holds no
// capability and logs nothing.

import type { PluginRequestInput, PluginRequestOutput, PluginRequests } from 'orca'
import type { OrcaWorkerApi, PanelRequestContext } from 'orca/worker'
import {
  LIMITS,
  PROFILES,
  type Failure,
  type Frame,
  type FrameCodec,
  type Profile,
  type Result,
  type Snapshot,
  type Space,
  type ViewerEnd
} from '../src/protocol.ts'
import { done, errorText, fail } from '../src/ui/core/result.ts'
import { CLIP_SIZE, clipFrames, STILL_JPEG_BASE64, STILL_SIZE } from './media/clip.ts'
import { recordedFrames, RECORDING_MS, RECORDING_SIZE } from './media/recording.ts'
import { SCENARIOS, type ScenarioName } from './scenarios.ts'
import { createScript, type ScriptedAct } from './scripted.ts'
import { SIDEBAR_SCENARIOS } from './sidebar-scenarios.ts'

const ALL = { ...SCENARIOS, ...SIDEBAR_SCENARIOS }

/** What `fixture.act` can be told to do, so a test or a shot can reach a state on purpose. */
export type Act =
  | { do: 'skip_seq' | 'new_epoch' }
  /** No pictures, for the viewer there is and any later one, until `resume`. */
  | { do: 'stall' | 'resume' }
  /** Every request fails, heartbeats included, and nothing is posted, until `online`. */
  | { do: 'offline' | 'online' }
  | { do: 'end'; why: ViewerEnd }
  | { do: 'rate_limited'; times?: number; retryAfterMs?: number }
  | { do: 'stale_lease'; times?: number }
  | ScriptedAct
  /** pasokon's health becomes that scenario's, and nothing else changes. */
  | { do: 'health'; like: ScenarioName }

type Call = { name: string; input: unknown }

declare module 'orca' {
  interface PluginRequests {
    'fixture.set': { input: { name: string }; output: Result }
    /** Every request the UI made, oldest first. */
    'fixture.calls': { output: Call[] }
    'fixture.clear': { output: Result }
    'fixture.act': { input: Act; output: Result }
  }
}

type Time = { now: () => number; setTimer: (run: () => void, ms: number) => () => void }

const realTime: Time = {
  now: () => Date.now(),
  setTimer: (run, ms) => {
    const timer = setTimeout(run, ms)
    return () => clearTimeout(timer)
  }
}

const VIDEO_MS = 1000 / 12
const STILL_MS = 1000 / PROFILES.idle.maxFps
const KEPT_CALLS = 5000
const AT_LIMIT = '3 computers are already running.'
const ENDED: Record<ViewerEnd, string> = {
  displaced: 'Live in the full tab.',
  space_stopped: 'This computer is no longer running.',
  timed_out: 'The picture timed out.',
  stream_failed: 'The picture failed.',
  sidecar_lost: 'pasokon stopped answering.'
}

type Viewer = {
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

let shutDown = () => {}

export default function activate(orca: OrcaWorkerApi, time: Time = realTime): void {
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
  // The rev starts at the clock, so a restarted worker is still ahead of what a surface holds.
  let state: Snapshot = { ...structuredClone<Snapshot>(SCENARIOS['agent-working']), rev: time.now() }
  let calls: Call[] = []
  let viewer: Viewer | null = null
  let opened = 0
  let cancel: (() => void) | null = null
  let rateLimits = 0
  let retryAfterMs = 0
  let staleLeases = 0
  let stalled = false
  let offline = false
  const script = createScript()
  /** The refusal a test asked for, as an answer. */
  const refused = () => {
    const why = script.refusal()
    return why && fail(why.code, why.message)
  }

  const find = (id: string) => state.spaces.find((s) => s.id === id)
  const isUp = (s: Space) => s.status.kind === 'running' || s.status.kind === 'busy'
  /** A remote computer takes no place: it is not counted, or refused for the limit. */
  const running = () => state.spaces.filter((s) => isUp(s) && s.backend !== 'remote').length
  const full = (backend: Space['backend']) => backend !== 'remote' && running() >= state.running.max
  const unknown = () => fail('space_not_found', errorText('space_not_found'))
  const gone = () => fail('viewer_gone', errorText('viewer_gone'))
  const stale = () => fail('stale_lease', errorText('stale_lease'))

  function publish(): void {
    state.running.count = running()
    state.rev++
    orca.panels.post('state.changed', state)
  }

  function stop(): void {
    cancel?.()
    cancel = null
    viewer = null
  }
  shutDown = stop

  function end(why: ViewerEnd): void {
    if (!viewer) return
    orca.panels.post('viewer.ended', { viewerId: viewer.id, why, message: ENDED[why] }, { panel: viewer.panel })
    stop()
  }

  /** Ends the viewer when its Space is no longer there to watch. */
  function watchable(): void {
    if (viewer && find(viewer.spaceId)?.status.kind !== 'running') end('space_stopped')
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
    if (offline) return schedule(stream.ms)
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

  /** Registers a contract request, noting that the UI made it. */
  function answer<K extends keyof PluginRequests>(
    name: K,
    handler: (input: PluginRequestInput<K>, context: PanelRequestContext) => PluginRequestOutput<K>
  ): void {
    orca.panels.handle(name, (input: PluginRequestInput<K>, context: PanelRequestContext) => {
      calls.push({ name, input: input ?? null })
      if (calls.length > KEPT_CALLS) calls.shift()
      if (offline) throw new Error('The fixture is offline.')
      return handler(input, context)
    })
  }

  answer('state.get', () => state)
  answer('setup.recheck', () => done(null))
  answer('setup.run', () => done(null))
  answer('setup.copyCommand', () => done(null))

  answer('space.create', ({ name, workspaceId, source }) => {
    const no = refused()
    if (no) return no
    if (full(source.kind)) return fail('space_limit_reached', AT_LIMIT)
    const id = `new-${state.spaces.length + 1}`
    state.spaces.push({
      id,
      name,
      backend: source.kind,
      guest: 'linux',
      workspace: workspaceId ? { id: workspaceId, name: state.focused?.name ?? workspaceId } : null,
      removedWorkspace: null,
      status: { kind: 'busy', op: 'creating' },
      lease: { owner: 'agent', epoch: 1, agent: null },
      lastActiveAt: time.now(),
      can: { teleport: false, clipboard: true, externalViewer: true, reset: true, suspend: true }
    })
    publish()
    return done({ spaceId: id })
  })

  answer('space.run', ({ spaceId, op }) => {
    const space = find(spaceId)
    if (!space) return unknown()
    const no = refused()
    if (no) return no
    if ((op === 'start' || op === 'resume' || op === 'restart' || op === 'reset') && !isUp(space) && full(space.backend))
      return fail('space_limit_reached', AT_LIMIT)
    if (op === 'delete') state.spaces = state.spaces.filter((s) => s !== space)
    else if (op === 'keep') space.removedWorkspace = null
    else if (op === 'suspend') space.status = { kind: 'suspended', why: 'person' }
    else if (op === 'stop') space.status = { kind: 'stopped' }
    else space.status = { kind: 'running' }
    watchable()
    publish()
    return done(null)
  })

  answer('space.logs', () => done(script.logs()))

  answer('orphan.run', ({ runtimeId, op }) => {
    const orphan = state.orphans.find((o) => o.runtimeId === runtimeId)
    if (!orphan) return unknown()
    let spaceId: string | null = null
    if (op === 'stop') orphan.running = false
    else {
      state.orphans = state.orphans.filter((o) => o !== orphan)
      if (op === 'reattach') {
        spaceId = `reattached-${runtimeId}`
        state.spaces.push({
          ...structuredClone<Space>(SCENARIOS.suspended.spaces[0]!),
          id: spaceId,
          name: orphan.label,
          workspace: null,
          status: orphan.running ? { kind: 'running' } : { kind: 'stopped' }
        })
      }
    }
    publish()
    return done({ spaceId })
  })

  answer('lease.take', ({ spaceId }) => {
    const space = find(spaceId)
    if (!space) return unknown()
    const lease = space.lease
    if (lease.owner !== 'human') {
      const request =
        lease.owner === 'agent_requested_human'
          ? { agentLabel: lease.agent.label, reason: lease.reason, waiting: true }
          : null
      space.lease = { owner: 'human', epoch: lease.epoch + 1, since: time.now(), request }
      publish()
    }
    // Taking a paused computer also starts it. A refused start leaves the person in control of it.
    let startError: Failure | null = null
    if (space.status.kind === 'suspended') {
      startError = script.refusal() ?? (full(space.backend) ? { code: 'space_limit_reached', message: AT_LIMIT } : null)
      if (!startError) {
        space.status = { kind: 'running' }
        publish()
      }
    }
    return done(startError ? { lease: space.lease, startError } : { lease: space.lease })
  })

  answer('lease.handBack', ({ spaceId, epoch }) => {
    const space = find(spaceId)
    if (!space) return unknown()
    if (staleLeases > 0) {
      staleLeases--
      return stale()
    }
    if (space.lease.owner === 'agent' || space.lease.epoch !== epoch) return stale()
    space.lease = { owner: 'agent', epoch: epoch + 1, agent: null }
    publish()
    return done({ lease: space.lease })
  })

  // Nothing here waits, so the slot is checked and claimed in one step: a viewer is live from then on.
  answer('viewer.open', ({ spaceId, profile, codecs, takeOver }, { panel }) => {
    const space = find(spaceId)
    if (!space) return unknown()
    if (space.status.kind !== 'running') return fail('space_not_running', errorText('space_not_running'))
    // A surface's open always replaces its own viewer, and it is not told: it asked.
    if (viewer?.panel === panel.id) stop()
    const silent = viewer !== null && time.now() - viewer.heardAt >= LIMITS.viewerSilenceMs
    if (viewer && !silent && !takeOver) return fail('viewer_elsewhere', errorText('viewer_elsewhere'))
    end(silent ? 'timed_out' : 'displaced')
    const id = `fixture-viewer-${++opened}`
    viewer = { id, spaceId, panel: panel.id, profile, codecs, epoch: 1, seq: 0, next: 0, heardAt: time.now() }
    schedule(VIDEO_MS)
    return done({ viewerId: id })
  })

  answer('viewer.setProfile', ({ viewerId, profile }) => {
    if (viewer?.id !== viewerId) return gone()
    const before = streamFor(viewer)
    viewer.profile = profile
    if (streamFor(viewer) !== before) {
      // The encoder restarts at another size, so a new epoch from a key frame.
      rewind(viewer, true)
      schedule(VIDEO_MS)
    }
    return done(null)
  })

  answer('viewer.heartbeat', ({ viewerId, needKey }) => {
    const live = viewer !== null && viewer.id === viewerId
    if (viewer && live) {
      viewer.heardAt = time.now()
      if (needKey) rewind(viewer)
    }
    return { rev: state.rev, viewer: live ? ('live' as const) : ('gone' as const) }
  })

  answer('viewer.close', ({ viewerId }) => {
    if (viewer?.id === viewerId) stop()
    return done(null)
  })

  answer('viewer.input', ({ viewerId, epoch }) => {
    if (rateLimits > 0) {
      rateLimits--
      throw Object.assign(new Error('Too many calls.'), { code: 'rate_limited', retryAfterMs })
    }
    if (viewer?.id !== viewerId) return gone()
    if (staleLeases > 0) {
      staleLeases--
      return stale()
    }
    const lease = find(viewer.spaceId)?.lease
    return lease?.owner === 'human' && lease.epoch === epoch ? done(null) : stale()
  })

  answer('tab.open', () => done(null))
  answer('external.prepare', () => done({ url: 'http://127.0.0.1:9/x/fixture/', expiresAt: time.now() + 60_000 }))

  const clipboard = ({ spaceId }: { spaceId: string }) =>
    find(spaceId)?.lease.owner === 'human' ? done({ bytes: 12 }) : stale()
  answer('clipboard.send', clipboard)
  answer('clipboard.fetch', clipboard)

  answer('teleport.apps', () => done({ apps: [{ id: 'browser', name: 'Web browser' }] }))
  answer('teleport.plan', () =>
    done({
      planId: 'plan-1',
      items: [
        { id: 'bookmarks', label: 'Bookmarks', bytes: 20_480, sensitive: false },
        { id: 'cookies', label: 'Cookies', bytes: 1_048_576, sensitive: true }
      ]
    })
  )
  answer('teleport.run', () => done(null))

  orca.panels.handle('fixture.set', ({ name }) => {
    if (!Object.hasOwn(ALL, name)) return fail('invalid_input', `There is no scenario ${name}.`)
    state = { ...structuredClone<Snapshot>(ALL[name as keyof typeof ALL]), rev: state.rev }
    script.reset()
    rateLimits = staleLeases = 0
    stalled = offline = false
    watchable()
    publish()
    return done(null)
  })
  orca.panels.handle('fixture.calls', () => calls)
  orca.panels.handle('fixture.clear', () => {
    calls = []
    return done(null)
  })
  orca.panels.handle('fixture.act', (act) => {
    if (act.do === 'refuse' || act.do === 'logs') {
      script.set(act)
    } else if (act.do === 'stall' || act.do === 'resume') {
      stalled = act.do === 'stall'
      // What comes after a stall starts from a key frame, as a restarted encoder would.
      if (!stalled && viewer) rewind(viewer, true)
    } else if (act.do === 'offline' || act.do === 'online') {
      offline = act.do === 'offline'
    } else if (act.do === 'rate_limited') {
      rateLimits = act.times ?? 1
      retryAfterMs = act.retryAfterMs ?? 2000
    } else if (act.do === 'stale_lease') {
      staleLeases = act.times ?? 1
    } else if (act.do === 'health') {
      state.health = structuredClone<Snapshot['health']>(SCENARIOS[act.like].health)
      publish()
    } else {
      if (!viewer) return gone()
      if (act.do === 'end') end(act.why)
      else if (act.do === 'skip_seq') viewer.seq++
      else rewind(viewer, true)
    }
    return done(null)
  })
}

export function deactivate(): void {
  shutDown()
}
