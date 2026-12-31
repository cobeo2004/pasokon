import { afterEach, assert, test } from 'orca/testing'
import type { Frame, Snapshot } from '../../protocol.ts'
import type { Request } from '../../ui/core/state/store.ts'
import { createViewerClient } from '../../ui/core/viewer/viewer-client.ts'
import { createFakeDaemon } from '../testing/fake-daemon.ts'
import { startWorker, stopRig, waitHealth, type Rig } from '../testing/rig.ts'
import { daemonSnapshot, daemonSpace } from '../testing/wire.ts'

let rig: Rig | null = null
afterEach(async () => {
  await stopRig(rig)
  rig = null
})

test('the UI viewer client opens, draws frames and closes against the real worker', async () => {
  const daemon = await createFakeDaemon({
    snapshot: daemonSnapshot({ spaces: [daemonSpace('app')] })
  })
  rig = await startWorker({ daemon })
  await waitHealth(rig)
  const r = rig
  const drawn: Frame[] = []
  const kinds: string[] = []
  let delivered = 0
  const client = createViewerClient({
    request: ((name: string, input: unknown) =>
      r.worker.request(name as 'state.get', input as never, { panel: 'panel' })) as Request,
    now: r.clock.now,
    setTimer: r.clock.setTimer,
    surface: 'panel',
    codecs: async () => ['h264', 'jpeg'],
    onFrame: (frame) => (drawn.push(frame), client.painted()),
    onState: (state) => kinds.push(state.kind),
    onRev: () => {},
    onUnanswered: () => {}
  })
  const deliver = () => {
    for (; delivered < r.worker.posts.length; delivered++) {
      const post = r.worker.posts[delivered]!
      if (post.event === 'viewer.frame') client.frame(post.payload as Frame)
      if (post.event === 'viewer.ended') {
        client.ended(post.payload as Parameters<typeof client.ended>[0])
      }
      if (post.event === 'state.changed') client.onSnapshot(post.payload as Snapshot)
    }
  }
  const pump = async (want: () => boolean): Promise<void> => {
    for (let i = 0; i < 400 && !want(); i++) {
      deliver()
      await new Promise<void>((resolve) => setImmediate(resolve))
      await r.clock.advance(1)
      deliver()
    }
  }

  client.open('app', true)
  await pump(() => client.viewerId !== null)
  const viewerId = client.viewerId
  assert.ok(viewerId)
  const stream = daemon.viewers.at(-1)
  assert.ok(stream)
  stream.frame({ epoch: 1, codec: 'h264', key: true, width: 1280, height: 800, timestampUs: 1000 }, new Uint8Array([1, 2, 3]))
  stream.frame({ epoch: 1, codec: 'h264', key: false, width: 1280, height: 800, timestampUs: 2000 }, new Uint8Array([4, 5, 6]))
  await pump(() => drawn.length >= 2)
  assert.equal(client.state.kind, 'live')
  assert.deepEqual(drawn.map((frame) => [frame.seq, frame.key]), [[1, true], [2, false]])
  assert.equal(drawn[0]!.data, 'AQID')

  client.close()
  await pump(() => stream.closed)
  assert.equal(client.state.kind, 'closed')
  assert.equal(client.viewerId, null)
  const beat = await r.worker.request('viewer.heartbeat', {
    viewerId, lastSeq: 0, needKey: false
  })
  assert.equal(beat.viewer, 'gone')
  client.dispose()
})
