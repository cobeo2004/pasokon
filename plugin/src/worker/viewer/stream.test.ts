import { afterEach, assert, test } from 'orca/testing'
import { errorText } from '../../ui/core/result.ts'
import { createFakeDaemon } from '../testing/fake-daemon.ts'
import { encodeViewerRecord } from '../testing/fake-viewer.ts'
import { startWorker, stopRig, until, waitHealth, type Rig } from '../testing/rig.ts'
import { daemonSnapshot, daemonSpace } from '../testing/wire.ts'
import { realDeps } from '../deps.ts'
import { openViewerStream } from './stream.ts'

const flushIO = async (turns = 8): Promise<void> => {
  for (let i = 0; i < turns; i++) await new Promise<void>((resolve) => setImmediate(resolve))
}

let rig: Rig | null = null
afterEach(async () => {
  await stopRig(rig)
  rig = null
})

test('the stream posts the viewer path and JSON body, and keeps bytes with no encoding', async () => {
  const daemon = await createFakeDaemon({
    snapshot: daemonSnapshot({ spaces: [daemonSpace('app')] })
  })
  const payload = new Uint8Array([0, 255, 128, 1, 2, 3])
  const seen: string[] = []
  let closed = 0
  const done = new Promise<void>((resolve) => {
    openViewerStream({
      deps: realDeps(),
      connection: { run: 1, port: daemon.port, token: daemon.token },
      spaceId: 'app',
      profile: 'tab',
      codecs: ['h264', 'jpeg'],
      handlers: {
        onRefused: () => assert.fail('refused'),
        onOpened: (id) => seen.push(`opened:${id}`),
        onFrame: (frame) => {
          seen.push(`frame:${frame.codec}:${frame.width}`)
          assert.deepEqual(Array.from(frame.payload), Array.from(payload))
        },
        onAgent: () => assert.fail('unexpected agent action'),
        onEnded: () => assert.fail('unexpected ending'),
        onBroken: () => assert.fail('broken'),
        onClosed: () => {
          closed += 1
          resolve()
        }
      }
    })
    daemon.override = (request) =>
      request.path.endsWith('/viewer')
        ? {
            stream: {
              opened: 'v1',
              records: [{
                header: { type: 'frame', epoch: 1, codec: 'h264', key: true, width: 1600, height: 1000, timestampUs: 5 },
                payload
              }],
              end: true
            }
          }
        : undefined
  })
  await flushIO()
  const request = daemon.requests.find((candidate) => candidate.path.endsWith('/viewer'))
  assert.equal(request?.method, 'POST')
  assert.equal(request?.path, '/v1/operator/spaces/app/viewer')
  assert.equal(request?.headers.authorization, `Bearer ${daemon.token}`)
  assert.equal(request?.headers['content-type'], 'application/json')
  assert.equal(request?.headers.origin, undefined)
  assert.deepEqual(request?.body, { profile: 'tab', codecs: ['h264', 'jpeg'] })
  await until(() => closed, (count) => count >= 1)
  assert.deepEqual(seen, ['opened:v1', 'frame:h264:1600'])
  await flushIO()
  assert.equal(closed, 1, 'onEnd exactly once')
  await daemon.close()
})

test('the viewer route encodes the space id, and abort closes the daemon connection', async () => {
  const daemon = await createFakeDaemon({
    snapshot: daemonSnapshot({ spaces: [daemonSpace('app/1')] })
  })
  rig = await startWorker({ daemon })
  await waitHealth(rig)
  const answer = await rig.worker.request(
    'viewer.open',
    { spaceId: 'app/1', profile: 'tab', codecs: ['h264', 'jpeg'], takeOver: true },
    { panel: 'panel' }
  )
  assert.ok(answer.ok)
  const request = daemon.requests.find((candidate) => candidate.path.endsWith('/viewer'))
  assert.equal(request?.path, '/v1/operator/spaces/app%2F1/viewer')
  const stream = daemon.viewers.at(-1)!
  assert.equal(stream.id, answer.value.viewerId)
  assert.deepEqual(await rig.worker.request('viewer.close', { viewerId: answer.value.viewerId }), {
    ok: true, value: null
  })
  await until(() => stream.closed, (closed) => closed)
})

test('a JSON error body at most 64 KiB is parsed; a larger one answers backend_failed and frees the slot', async () => {
  const daemon = await createFakeDaemon({
    snapshot: daemonSnapshot({ spaces: [daemonSpace('app')] })
  })
  rig = await startWorker({ daemon })
  await waitHealth(rig)
  const body = JSON.stringify({ error: { code: 'space_not_running', message: 'Not up.' } })
  const atLimit = body + ' '.repeat(64 * 1024 - body.length)
  daemon.override = (request) =>
    request.path.endsWith('/viewer') ? { status: 409, raw: atLimit } : undefined
  assert.deepEqual(
    await rig.worker.request('viewer.open', { spaceId: 'app', profile: 'tab', codecs: ['h264'], takeOver: true }),
    { ok: false, error: { code: 'space_not_running', message: 'Not up.' } }
  )
  daemon.override = (request) =>
    request.path.endsWith('/viewer') ? { status: 500, raw: 'x'.repeat(64 * 1024 + 1) } : undefined
  assert.deepEqual(
    await rig.worker.request('viewer.open', { spaceId: 'app', profile: 'tab', codecs: ['h264'], takeOver: true }),
    { ok: false, error: { code: 'backend_failed', message: errorText('backend_failed') } }
  )
  daemon.override = null
  const again = await rig.worker.request(
    'viewer.open',
    { spaceId: 'app', profile: 'tab', codecs: ['h264'], takeOver: true },
    { panel: 'tab' }
  )
  assert.ok(again.ok, 'the slot was freed after the errors')
})
