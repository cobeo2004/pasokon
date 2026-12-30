import { afterEach, assert, test } from 'orca/testing'
import type { Frame } from '../src/protocol.ts'
import type { Request } from '../src/ui/core/state/store.ts'
import { createViewerClient } from '../src/ui/core/viewer/viewer-client.ts'
import { settle } from '../src/ui/testing/fake-clock.ts'
import { start, stopWorker } from './worker/rig.ts'

afterEach(stopWorker)

/** A panel and a tab, each with its viewer client, on one fixture worker. */
async function surfaces() {
  const f = await start()
  const clients: ReturnType<typeof createViewerClient>[] = []
  let delivered = 0
  let muted = false
  async function run(ms: number) {
    for (let t = 0; t < ms; t += 100) {
      await f.clock.advance(100)
      for (; delivered < f.w.posts.length; delivered++) {
        const { event, payload, panel } = f.w.posts[delivered]!
        // `viewer.frame` and `viewer.ended` go to one surface only.
        const client = clients[panel === 'panel' ? 0 : 1]!
        if (event === 'viewer.frame' && !muted) client.frame(payload as Frame)
        if (event === 'viewer.ended') client.ended(payload as Parameters<typeof client.ended>[0])
      }
      await settle()
    }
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
      return f.w.request(name as 'state.get', input as never, { panel: kind })
    }
    const client = createViewerClient({
      request: request as unknown as Request,
      now: f.clock.now,
      setTimer: f.clock.setTimer,
      surface: kind,
      codecs: async () => ['h264', 'jpeg'],
      onFrame() {},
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
  return { f, run, mute: (on: boolean) => (muted = on), panel: surface('panel'), tab: surface('tab') }
}

test('a panel that timed out while hidden does not take the picture back from the tab; Show here does', async () => {
  const { run, panel, tab } = await surfaces()
  panel.client.open('app', true)
  await run(500)
  assert.equal(panel.shows(), 'live')
  panel.sleep(true)
  await run(10_000)
  assert.equal(panel.shows(), 'timed_out')
  tab.client.open('app', true)
  await run(500)
  panel.sleep(false)
  await run(5000)
  assert.deepEqual([panel.shows(), tab.shows()], ['displaced', 'live'])
  panel.client.open('app', true) // Show here
  await run(500)
  assert.deepEqual([panel.shows(), tab.shows()], ['live', 'displaced'])
})

test('a heartbeat answering gone before the displaced post does not take the picture back either', async () => {
  const { f, run, panel, tab } = await surfaces()
  panel.client.open('app', true)
  await run(500)
  tab.client.open('app', true)
  await f.clock.advance(2000) // the panel's heartbeat is answered before any post reaches it
  assert.equal(panel.shows(), 'displaced')
  await run(5000)
  assert.deepEqual([panel.shows(), tab.shows()], ['displaced', 'live'])
})

test('with nobody else live, a panel that timed out reopens by itself', async () => {
  const { run, panel } = await surfaces()
  panel.client.open('app', true)
  await run(500)
  panel.sleep(true)
  await run(10_000)
  assert.equal(panel.shows(), 'timed_out')
  panel.sleep(false)
  await run(1000)
  assert.equal(panel.shows(), 'live')
})

test('a lost close does not keep the panel from its own picture', async () => {
  const { run, mute, panel } = await surfaces()
  panel.client.open('app', true)
  await run(1000)
  mute(true) // no frame reaches it: silent for 10 s by 11 s in
  await run(9500)
  panel.limit('viewer.close', 'viewer.open')
  await run(1000)
  mute(false)
  await run(5000)
  assert.equal(panel.shows(), 'live')
  assert.deepEqual(panel.asked, [true, false, false])
})

test('a Show here held 5 s by a rate limit does not take the picture from the tab chosen meanwhile', async () => {
  const { run, panel, tab } = await surfaces()
  panel.client.open('app', true)
  await run(500)
  tab.client.open('app', true)
  await run(500)
  panel.limitFor(5000)
  panel.limit('viewer.open')
  panel.client.open('app', true) // Show here
  await run(1000)
  tab.client.open('app', true) // and back to the tab after all
  await run(6000)
  assert.deepEqual([panel.shows(), tab.shows()], ['displaced', 'live'])
  assert.deepEqual(panel.asked, [true, true, false])
})
