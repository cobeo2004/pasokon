// A surface on a fake browser and a worker that does what a test tells it, for `view/surface/`'s tests.

import type { AgentAction, Snapshot, Space } from '../../protocol.ts'
import { done } from '../core/result.ts'
import { selectSpace } from '../core/state/selection.ts'
import { createSurface, type Choose } from '../view/surface/surface.ts'
import { fakeClock, settle } from './fake-clock.ts'
import { short } from './fake-space.ts'
import { frame } from './frames.ts'
import { agentLease, humanLease, snapshot, space } from './snapshots.ts'

type Call = { name: string; input: any; options: unknown; at: number }

/** A surface on a fake browser and a worker that does what a test tells it. */
export function rig({ kind = 'panel' as 'panel' | 'tab', choose = selectSpace as Choose, spaces = [space('app'), space('web')] } = {}) {
  const clock = fakeClock(1000)
  const calls: Call[] = []
  const posted: Record<string, (payload: any) => void> = {}
  const listeners = new Map<string, Set<() => void>>()
  const events = {
    addEventListener(type: string, run: () => void) {
      listeners.set(type, (listeners.get(type) ?? new Set()).add(run))
    },
    removeEventListener(type: string, run: () => void) {
      listeners.get(type)?.delete(run)
    }
  }
  let focused = 0
  /** The animation frames waiting, while a test holds them. */
  let paints: (() => void)[] | null = null
  const canvas = {
    width: 0,
    height: 0,
    tabIndex: -1,
    className: '',
    setAttribute() {},
    focus: () => void focused++,
    getContext: () => ({ drawImage() {} })
  }
  const view = {
    ...events,
    performance: { now: clock.now },
    setTimeout: (run: () => void, ms: number) => clock.setTimer(run, ms),
    clearTimeout: (cancel: () => void) => cancel(),
    requestAnimationFrame: (run: () => void) => void (paints ? paints.push(run) : run()),
    createImageBitmap: async () => ({ width: 640, height: 400, close() {} })
  }
  // The focus stays on the body, in a document that has it, unless a test says otherwise.
  const body = {}
  const document = { ...events, visibilityState: 'visible', defaultView: view, createElement: () => canvas, body, activeElement: body, hasFocus: () => true }

  let state: Snapshot = snapshot(1, { spaces })
  let viewers = 0
  let seq = 0
  let rev = 1
  const find = (id: string) => state.spaces.find((s) => s.id === id)!
  /** Changes the worker's Snapshot; `post` sends it, as the worker does unless a post is dropped. */
  function change(id: string, over: Partial<Space>): void {
    state = { ...state, rev: ++rev, spaces: state.spaces.map((s) => (s.id === id ? { ...s, ...over } : s)) }
  }
  const post = () => posted['state.changed']!(state)
  const answers: Record<string, (input: any) => unknown> = {
    'state.get': () => state,
    'viewer.open': () => done({ viewerId: `v${++viewers}` }),
    'viewer.heartbeat': () => ({ rev: state.rev, viewer: 'live' }),
    'viewer.close': () => done(null),
    'viewer.setProfile': () => done(null),
    'viewer.input': () => done(null),
    'lease.take': ({ spaceId }) => {
      change(spaceId, { lease: humanLease(find(spaceId).lease.epoch + 1) })
      return done({ lease: find(spaceId).lease })
    },
    'lease.handBack': ({ spaceId }) => {
      change(spaceId, { lease: agentLease(find(spaceId).lease.epoch + 1) })
      return done({ lease: find(spaceId).lease })
    }
  }
  const external: string[] = []
  /** `orca.secrets`, empty: a surface here has no page key. */
  const secrets = new Map<string, string>()
  /** `down` refuses everything at once; `silent` answers nothing, so only a timeout ends a request. */
  let worker: 'up' | 'down' | 'silent' = 'up'
  let document_: ((doc: unknown) => void) | undefined
  let settings: unknown = undefined
  let settingsChanged: (() => void) | undefined
  const orca = {
    locale: 'en-AU',
    secrets: {
      get: async (key: string) => secrets.get(key) ?? null,
      set: async (key: string, value: string) => void secrets.set(key, value),
      delete: async (key: string) => void secrets.delete(key)
    },
    plugin: {
      request(name: string, input?: unknown, options?: unknown) {
        calls.push({ name, input, options, at: clock.now() - 1000 })
        if (worker === 'down') return Promise.reject(Object.assign(new Error('gone'), { code: 'action_failed' }))
        if (worker === 'silent') {
          // As Orca's own bridge does: 30 s unless the call asks for less.
          const wait = (options as { timeoutMs?: number } | undefined)?.timeoutMs ?? 30_000
          return new Promise((_, reject) =>
            clock.setTimer(() => reject(Object.assign(new Error('late'), { code: 'timeout' })), wait)
          )
        }
        return Promise.resolve().then(() => answers[name]!(input))
      },
      on(event: string, handler: (payload: any) => void) {
        posted[event] = handler
        return { dispose: () => delete posted[event] }
      }
    },
    settings: {
      get: async () => {
        if (settings === undefined) throw Object.assign(new Error('no'), { code: 'capability_denied' })
        return settings
      },
      onDidChange(listener: () => void) {
        settingsChanged = listener
        return { dispose() {} }
      }
    },
    shell: { openExternal: (url: string) => (external.push(url), Promise.resolve({ opened: true })) },
    document: {
      onDidChange(handler: (doc: unknown) => void) {
        document_ = handler
        return { dispose() {} }
      }
    }
  }

  const surface = createSurface({ kind, orca: orca as never, document: document as never, choose })
  let changes = 0
  surface.onChange(() => changes++)
  const sent = (name: string) => calls.filter((call) => call.name === name).map((call) => call.input)

  const r = {
    clock,
    surface,
    calls,
    sent,
    answers,
    canvas,
    document,
    external,
    secrets,
    change,
    post,
    listeners,
    /** The worker posts what the agent does, for that viewer. */
    agent: (viewerId: string, actions: AgentAction[]) => posted['viewer.agent']?.({ viewerId, actions }),
    /** True while the surface listens for that post. */
    posted: (event: string) => event in posted,
    changes: () => changes,
    focused: () => focused,
    worker(next: typeof worker) {
      worker = next
    },
    /** When each `name` was asked, in ms since the surface opened. */
    times: (name: string) => calls.filter((call) => call.name === name).map((call) => call.at),
    opens: () => sent('viewer.open').map((input) => [input.spaceId, input.takeOver]),
    /** No animation frame runs until `paint`. */
    holdPaint: () => void (paints = []),
    paint: () => paints?.splice(0).forEach((run) => run()),
    /** The events of every `viewer.input`, flattened to short names. */
    typed: () =>
      sent('viewer.input').flatMap((input) =>
        input.events.map((e: any) => (e.kind === 'key' ? `${e.code}${e.down ? '+' : '-'}` : `${e.kind}@${input.epoch}`))
      ),
    async picture() {
      posted['viewer.frame']!(frame(++seq, { viewerId: `v${viewers}`, codec: 'jpeg', key: true }))
      await settle()
    },
    async ended(why: string) {
      posted['viewer.ended']!({ viewerId: `v${viewers}`, why, message: why })
      await settle()
    },
    async file(text: string) {
      document_!({ content: { kind: 'text', text } })
      await settle()
    },
    async setting(value: unknown) {
      settings = value
      settingsChanged!()
      await settle()
    },
    /** Takes control and gets a picture, so input goes out. */
    async control() {
      await settle()
      await surface.takeControl()
      await settle()
      await r.picture()
    }
  }
  return r
}

export const keyPress = (code: string) => ({ key: code, code, repeat: false, shiftKey: false, ctrlKey: false, altKey: false, metaKey: false })
export const rateLimited = () => Promise.reject(Object.assign(new Error('slow down'), { code: 'rate_limited', retryAfterMs: 8000 }))

/** The events of every `viewer.input`, as `KeyA+` and `left-`. */
export const keysSent = (r: ReturnType<typeof rig>) => r.sent('viewer.input').flatMap((input) => input.events.map(short))
export const hold = (r: ReturnType<typeof rig>) => {
  r.surface.keyDown(keyPress('ShiftLeft'))
  r.surface.pointer({ kind: 'button', button: 'left', down: true, x: 0.5, y: 0.5, mods: [] })
}
/** Answers with `value` after `ms` on the fake clock. */
export const after = <T>(r: ReturnType<typeof rig>, ms: number, value: () => T) =>
  new Promise<T>((resolve) => r.clock.setTimer(() => resolve(value()), ms))
/** How many `viewer.input` calls came after `lease.handBack` was asked. */
export const sentAfterHandBack = (r: ReturnType<typeof rig>) =>
  r.calls.slice(r.calls.findIndex((call) => call.name === 'lease.handBack') + 1).filter((call) => call.name === 'viewer.input').length
export const rateLimit = (retryAfterMs: number) => () =>
  Promise.reject(Object.assign(new Error('slow down'), { code: 'rate_limited', retryAfterMs }))
