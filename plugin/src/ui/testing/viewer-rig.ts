import type { FrameCodec, Lease, Snapshot, ViewerEnd } from '../../protocol.ts'
import { fakeClock, settle } from './fake-clock.ts'
import { frame } from './frames.ts'
import { agentLease, snapshot, space } from './snapshots.ts'
import { done } from '../core/result.ts'
import type { Request } from '../core/state/store.ts'
import type { ViewerState } from '../core/viewer/viewer.ts'
import { createViewerClient } from '../core/viewer/viewer-client.ts'

export type Beat = { viewerId: string | null; lastSeq: number; needKey: boolean }

/** A client on a fake clock, with a worker that says yes to everything unless a test changes it. */
export function rig({
  surface = 'panel' as 'panel' | 'tab',
  codecs = ['h264', 'jpeg'] as FrameCodec[]
} = {}) {
  const clock = fakeClock(1000)
  const calls: { name: string; input: any }[] = []
  const states: ViewerState[] = []
  const drawn: number[] = []
  const revs: [number, number][] = []
  /** When the client said that heartbeats go unanswered. */
  const unanswered: number[] = []
  let opened = 0
  const answers: Record<string, (input: any) => unknown> = {
    'viewer.open': () => done({ viewerId: `v${++opened}` }),
    'viewer.heartbeat': () => ({ rev: 1, viewer: 'live' }),
    'viewer.close': () => done(null),
    'viewer.setProfile': () => done(null)
  }
  const request = (name: string, input: unknown) => {
    calls.push({ name, input })
    return Promise.resolve().then(() => answers[name]!(input))
  }
  const client = createViewerClient({
    request: request as unknown as Request,
    now: clock.now,
    setTimer: clock.setTimer,
    surface,
    codecs: async () => codecs,
    onFrame: (f) => drawn.push(f.seq),
    onState: (s) => states.push(s),
    onRev: (rev, sentAt) => revs.push([rev, sentAt]),
    onUnanswered: () => unanswered.push(clock.now())
  })
  const sent = (name: string) => calls.filter((call) => call.name === name).map((call) => call.input)

  return {
    clock,
    client,
    answers,
    states,
    drawn,
    revs,
    unanswered,
    sent,
    opens: () => sent('viewer.open').length,
    asks: () => (sent('viewer.heartbeat') as Beat[]).filter((beat) => beat.needKey).length,
    state: () => client.state,
    async open(spaceId = 'app', takeOver = true) {
      client.open(spaceId, takeOver)
      await settle()
    },
    /** A frame for whichever viewer is open now, its picture read and painted. */
    async picture(seq: number, over: Parameters<typeof frame>[1] = {}) {
      const handedOn = drawn.length
      client.frame(frame(seq, { viewerId: client.viewerId!, key: true, ...over }))
      if (drawn.length > handedOn) client.decoded() // the player reads only what it is handed
      client.painted()
      await settle()
    },
    async ended(why: ViewerEnd, viewerId = client.viewerId!) {
      client.ended({ viewerId, why, message: `ended: ${why}` })
      await settle()
    },
    async see(next: Snapshot) {
      client.onSnapshot(next)
      await settle()
    },
    /** A still every 2 s for this long, as the idle profile sends. */
    async stills(ms: number) {
      for (let passed = 0, seq = clock.now(); passed < ms; passed += 2000) {
        client.frame(frame(++seq, { viewerId: client.viewerId!, codec: 'jpeg', key: true }))
        client.decoded()
        client.painted()
        await clock.advance(2000)
      }
    }
  }
}

export const shown = (rev: number, status: 'running' | 'stopped' = 'running', health: 'ok' | 'blocked' = 'ok', lease?: Lease) =>
  snapshot(rev, {
    health: { state: health, checks: [] },
    spaces: [space('app', { status: { kind: status }, lease: lease ?? agentLease() })]
  })

/** A promise a test settles when it likes. */
export function deferred<T>() {
  let resolve!: (value: T) => void
  const promise = new Promise<T>((r) => (resolve = r))
  return { promise, resolve }
}

export type Rig = ReturnType<typeof rig>
export const tookOver = (r: Rig) => r.sent('viewer.open').map((input) => input.takeOver)
