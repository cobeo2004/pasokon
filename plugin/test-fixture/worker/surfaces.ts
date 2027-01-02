// A panel and a tab, each with its viewer client, on one stand-in worker: for what two views do to each
// other, as there is one live picture for all computers.

import type { Frame, Snapshot, SpaceStatus } from '../../src/protocol.ts'
import type { Request } from '../../src/ui/core/state/store.ts'
import { fail } from '../../src/ui/core/result.ts'
import { createViewerClient } from '../../src/ui/core/viewer/viewer-client.ts'
import { settle } from '../../src/ui/testing/fake-clock.ts'
import { start } from './rig.ts'

export async function surfaces() {
  const f = await start()
  const clients: ReturnType<typeof createViewerClient>[] = []
  let delivered = 0
  let muted = false
  /** How long after the panel the tab gets each Snapshot: Orca posts to each frame apart. */
  let tabLate = 0
  const toTab: { at: number; snapshot: Snapshot }[] = []
  /** The service has gone: as pasokon's worker does, and the stand-in does not, opens are refused. */
  let serviceGone = false
  /** Hands on what the worker has posted. */
  async function deliver() {
    for (; delivered < f.w.posts.length; delivered++) {
      const { event, payload, panel } = f.w.posts[delivered]!
      if (event === 'state.changed') {
        const snapshot = structuredClone(payload as Snapshot)
        clients[0]!.onSnapshot(snapshot)
        toTab.push({ at: f.clock.now() + tabLate, snapshot })
        continue
      }
      // `viewer.frame` and `viewer.ended` go to one surface only.
      const client = clients[panel === 'panel' ? 0 : 1]!
      if (event === 'viewer.frame' && !muted) client.frame(payload as Frame)
      if (event === 'viewer.ended') client.ended(payload as Parameters<typeof client.ended>[0])
    }
    while (toTab[0] && toTab[0].at <= f.clock.now()) clients[1]!.onSnapshot(toTab.shift()!.snapshot)
    await settle()
  }
  async function run(ms: number) {
    for (let t = 0; t < ms; t += 100) {
      await f.clock.advance(100)
      await deliver()
    }
  }
  /** That computer becomes this, and the views hear of it at once, the tab as late as `see` said. */
  async function becomes(spaceId: string, status: SpaceStatus) {
    await f.w.request('fixture.act', { do: 'status', spaceId, status })
    await deliver()
  }
  /** Both surfaces get the Snapshot, as they do when they open. */
  async function see(late = 0) {
    tabLate = late
    const snapshot = structuredClone(await f.state())
    for (const client of clients) client.onSnapshot(snapshot)
  }
  function surface(kind: 'panel' | 'tab') {
    let asleep = false
    const limited = new Set<string>()
    let wait = 1000
    const asked: boolean[] = []
    const request = (name: string, input: unknown) => {
      if (asleep && name === 'viewer.heartbeat') return new Promise(() => {})
      if (name === 'viewer.open') asked.push((input as { takeOver: boolean }).takeOver)
      if (limited.delete(name)) {
        return Promise.reject(Object.assign(new Error('slow down'), { code: 'rate_limited', retryAfterMs: wait }))
      }
      if (serviceGone && name === 'viewer.open') return Promise.resolve(fail('not_ready', 'Not yet.'))
      return f.w.request(name as 'state.get', input as never, { panel: kind })
    }
    const client = createViewerClient({
      request: request as unknown as Request,
      now: f.clock.now,
      setTimer: f.clock.setTimer,
      surface: kind,
      codecs: async () => ['h264', 'jpeg'],
      // It stands in for the player, so it reports each picture decoded too.
      onFrame: () => (client.decoded(), client.painted()),
      onState() {},
      onRev() {},
      onUnanswered() {}
    })
    clients.push(client)
    return {
      client,
      /** The `takeOver` of each open. */
      asked,
      /** The next call of each of these names is rate limited. */
      limit: (...names: string[]) => names.forEach((name) => limited.add(name)),
      /** How long those rate limits say to wait. */
      limitFor: (ms: number) => (wait = ms),
      shows: () => (client.state.kind === 'ended' ? client.state.why : client.state.kind),
      /** Hidden so hard that even its heartbeats stop, or back again. */
      sleep(on: boolean) {
        asleep = on
        client.setVisible(!on)
      }
    }
  }
  const service = (on: boolean) => (serviceGone = !on)
  return { f, run, see, becomes, service, mute: (on: boolean) => (muted = on), panel: surface('panel'), tab: surface('tab') }
}

export type Surfaces = Awaited<ReturnType<typeof surfaces>>
