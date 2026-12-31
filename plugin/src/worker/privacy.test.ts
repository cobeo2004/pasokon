import { afterEach, assert, test } from 'orca/testing'
import type { Failure, Result } from '../protocol.ts'
import { createFakeDaemon } from './testing/fake-daemon.ts'
import { startWorker, stopRig, waitHealth, type Rig } from './testing/rig.ts'
import { askingLease, daemonSnapshot, daemonSpace } from './testing/wire.ts'

const NOTE = 'NOTE-MARKER-1a2b3c'
const REASON = 'REASON-MARKER-4d5e6f'
const REMOTE = 'REMOTE-TOKEN-MARKER-7g8h9i'
const OPERATOR = 'OPERATOR-TOKEN-MARKER-0j1k2l'

let rig: Rig | null = null
afterEach(async () => {
  await stopRig(rig)
  rig = null
})

test('note, reason and token markers reach no log, error, or (tokens) post', async () => {
  const daemon = await createFakeDaemon({
    token: OPERATOR,
    snapshot: daemonSnapshot({
      spaces: [
        daemonSpace('app', {
          name: 'App',
          lease: askingLease({ reason: REASON, agent: { label: 'Claude' } })
        })
      ]
    })
  })
  const r = await startWorker({ daemon })
  rig = r
  await waitHealth(r)
  const errors: Failure[] = []
  const keep = (result: Result<unknown>) => {
    if (!result.ok) errors.push(result.error)
    return result
  }

  const first = await r.worker.request('state.get')
  assert.ok(JSON.stringify(first).includes(REASON), 'the reason reaches the UI through the Snapshot')

  keep(
    await r.worker.request('lease.handBack', {
      spaceId: 'app',
      epoch: 2,
      note: NOTE
    })
  )
  keep(
    await r.worker.request('space.create', {
      name: 'Remote',
      workspaceId: null,
      source: { kind: 'remote', url: 'https://box.example', token: REMOTE }
    })
  )
  daemon.override = () => ({ status: 409, json: { error: { code: 'stale_lease', message: 'Control moved.' } } })
  keep(await r.worker.request('lease.handBack', { spaceId: 'app', epoch: 2, note: NOTE }))
  daemon.override = null

  // A refused token must not come back in an error either.
  daemon.setToken('some-other-token')
  keep(await r.worker.request('space.run', { spaceId: 'app', op: 'stop' }))
  daemon.setToken(OPERATOR)

  const logs = r.worker.logs.join('\n')
  const posts = JSON.stringify(r.worker.posts)
  const failureText = JSON.stringify(errors)
  for (const marker of [NOTE, REASON, REMOTE, OPERATOR]) {
    assert.equal(logs.includes(marker), false, `log has ${marker}`)
    assert.equal(failureText.includes(marker), false, `error has ${marker}`)
  }
  for (const token of [REMOTE, OPERATOR]) {
    assert.equal(posts.includes(token), false, `post has ${token}`)
  }
  assert.equal(r.worker.refusals.length, 0)
})

test('typed keys, positions, frame bytes and viewer ids reach no log and no error', async () => {
  const daemon = await createFakeDaemon({
    snapshot: daemonSnapshot({ spaces: [daemonSpace('app')] })
  })
  const TYPED = 'TYPED-KEY-MARKER-9z8y7x'
  const CODE = 'CODE-MARKER-6w5v4u'
  const FRAME = 'FRAME-BYTES-MARKER-3t2s1r'
  const r = await startWorker({ daemon })
  rig = r
  await waitHealth(r)
  const opened = await r.worker.request(
    'viewer.open',
    { spaceId: 'app', profile: 'panel', codecs: ['h264', 'jpeg'], takeOver: true },
    { panel: 'panel' }
  )
  assert.ok(opened.ok)
  const viewerId = opened.value.viewerId
  const errors: Failure[] = []
  const keep = (result: Result<unknown>) => {
    if (!result.ok) errors.push(result.error)
    return result
  }
  const stream = daemon.viewers.at(-1)!
  stream.frame({ epoch: 1, codec: 'h264', key: true, width: 960, height: 600, timestampUs: 1 },
    new TextEncoder().encode(FRAME))
  for (let i = 0; i < 20; i++) await new Promise<void>((resolve) => setImmediate(resolve))
  await r.clock.advance(0)

  daemon.override = (request) =>
    request.path.endsWith('/input')
      ? { status: 409, json: { error: { code: 'stale_lease', message: 'Control moved.' } } }
      : undefined
  keep(await r.worker.request('viewer.input', {
    viewerId,
    epoch: 1,
    events: [
      { kind: 'move', x: 0.25, y: 0.75, mods: [] },
      { kind: 'key', key: TYPED, code: CODE, down: true, repeat: false, mods: [] },
      { kind: 'key', key: TYPED, code: CODE, down: false, repeat: false, mods: [] }
    ]
  }))
  keep(await r.worker.request('viewer.input', {
    viewerId,
    epoch: 1,
    events: [{ kind: 'key', key: TYPED.repeat(10), code: CODE, down: true, repeat: false, mods: [] }]
  }))
  const logs = r.worker.logs.join('\n')
  const failureText = JSON.stringify(errors)
  const postText = JSON.stringify(r.worker.posts.filter((post) => post.event !== 'viewer.frame'))
  const frameBase64 = Buffer.from(new TextEncoder().encode(FRAME)).toString('base64')
  for (const marker of [TYPED, CODE, FRAME, frameBase64]) {
    assert.equal(logs.includes(marker), false, `log has ${marker}`)
    assert.equal(failureText.includes(marker), false, `error has ${marker}`)
  }
  assert.equal(logs.includes(viewerId), false, 'log has viewer id')
  assert.equal(failureText.includes(viewerId), false, 'error has viewer id')
  assert.equal(postText.includes(TYPED), false, 'input is never posted')
  assert.equal(postText.includes(viewerId), false, 'no other post has the viewer id')
})
