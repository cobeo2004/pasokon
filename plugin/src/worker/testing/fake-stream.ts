// A controllable fake `deps.stream` and helpers for viewer tests.

import { assert } from 'orca/testing'
import type { Profile } from '../../protocol.ts'
import type { Stream, StreamCall } from '../deps.ts'
import { createFakeDaemon, type FakeDaemon } from './fake-daemon.ts'
import { encodeViewerRecord } from './fake-viewer.ts'
import { startWorker, until, waitHealth, type Rig } from './rig.ts'
import { daemonSnapshot, daemonSpace } from './wire.ts'

export type FakeStreamCall = {
  port: number
  path: string
  headers: Record<string, string>
  body: string | null
  onHead: StreamCall['onHead']
  onData: StreamCall['onData']
  onEnd: StreamCall['onEnd']
  aborted: boolean
}

export function fakeStream() {
  const calls: FakeStreamCall[] = []
  const stream: Stream = (call) => {
    const entry: FakeStreamCall = { ...call, aborted: false }
    calls.push(entry)
    return {
      abort() {
        if (entry.aborted) return
        entry.aborted = true
        entry.onEnd()
      }
    }
  }
  return { calls, stream }
}

export const encode = (header: Record<string, unknown>, payload?: Uint8Array): Uint8Array =>
  encodeViewerRecord(header, payload)
export const opened = (id: string): Uint8Array => encode({ type: 'opened', viewerId: id })
export const frame = (payload: Uint8Array, over: Record<string, unknown> = {}): Uint8Array =>
  encode({ type: 'frame', epoch: 1, codec: 'h264', key: true, width: 640, height: 400, timestampUs: 1, ...over }, payload)
export const join = (parts: Uint8Array[]): Uint8Array => {
  const out = new Uint8Array(parts.reduce((sum, part) => sum + part.length, 0))
  let at = 0
  for (const part of parts) {
    out.set(part, at)
    at += part.length
  }
  return out
}
export const flushIO = async (turns = 8): Promise<void> => {
  for (let i = 0; i < turns; i++) await new Promise<void>((resolve) => setImmediate(resolve))
}
export const endedPosts = (r: Rig) =>
  r.worker.posts.filter((post) => post.event === 'viewer.ended') as {
    payload: { viewerId: string; why: string; message: string }
    panel?: string
  }[]
export const framePosts = (r: Rig) =>
  r.worker.posts.filter((post) => post.event === 'viewer.frame') as {
    payload: { viewerId: string; seq: number; codec: string; key: boolean; data: string; width: number; height: number }
    panel?: string
  }[]

export function deferred<T>() {
  let resolve!: (value: T) => void
  const promise = new Promise<T>((r) => { resolve = r })
  return { promise, resolve }
}

export async function startViewerRig(options: { snapshot?: ReturnType<typeof daemonSnapshot>; daemon?: FakeDaemon } = {}) {
  const daemon =
    options.daemon ??
    (await createFakeDaemon({
      snapshot: options.snapshot ?? daemonSnapshot({ spaces: [daemonSpace('app')] })
    }))
  const fake = fakeStream()
  const r = await startWorker({ daemon, stream: fake.stream })
  await waitHealth(r)
  return { r, daemon, fake }
}

export type BeginOptions = {
  panel?: string
  spaceId?: string
  profile?: Profile
  takeOver?: boolean
}

export async function beginOpen(r: Rig, f: ReturnType<typeof fakeStream>, over: BeginOptions = {}) {
  const panel = over.panel ?? 'panel'
  const before = f.calls.length
  const answer = r.worker.request(
    'viewer.open',
    {
      spaceId: over.spaceId ?? 'app',
      profile: over.profile ?? 'panel',
      codecs: ['h264', 'jpeg'],
      takeOver: over.takeOver ?? true
    },
    { panel }
  )
  await until(() => f.calls.length, (count) => count > before)
  return { answer, call: f.calls.at(-1)! }
}

export async function openOk(
  r: Rig,
  f: ReturnType<typeof fakeStream>,
  id: string,
  over: BeginOptions = {}
) {
  const { answer, call } = await beginOpen(r, f, over)
  call.onHead(200)
  call.onData(opened(id))
  const result = await answer
  assert.ok(result.ok)
  return { call, id, result }
}
