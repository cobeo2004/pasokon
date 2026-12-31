import { afterEach, assert, test } from 'orca/testing'
import type { AgentAction } from '../../protocol.ts'
import { encode, frame, join, openOk, startViewerRig } from '../testing/fake-stream.ts'
import { until, stopRig, type Rig } from '../testing/rig.ts'

let rig: Rig | null = null
afterEach(async () => {
  await stopRig(rig)
  rig = null
})

const agentPosts = (r: Rig) =>
  r.worker.posts.filter((post) => post.event === 'viewer.agent') as {
    payload: { viewerId: string; actions: AgentAction[] }
    panel?: string
  }[]

const agentRecord = (seq: number): Uint8Array =>
  encode({
    type: 'agent',
    actions: [{ seq, at: seq, kind: 'move', x: 0.5, y: 0.5 }]
  })

test('an agent record shares the frame queue and close stops what waits', async () => {
  const { r, fake } = await startViewerRig()
  rig = r
  const { call, id } = await openOk(r, fake, 'v1', { panel: 'panel' })
  call.onData(join([frame(new Uint8Array([1])), agentRecord(1)]))
  await r.clock.advance(0)
  const from = r.worker.posts.length
  assert.deepEqual(
    r.worker.posts.slice(from - 2).map((post) => post.event),
    ['viewer.frame', 'viewer.agent']
  )
  assert.deepEqual(agentPosts(r), [{
    event: 'viewer.agent',
    payload: { viewerId: id, actions: [{ seq: 1, at: 1, kind: 'move', x: 0.5, y: 0.5 }] },
    panel: 'panel'
  }])

  call.onData(agentRecord(2))
  await r.clock.advance(0)
  assert.deepEqual(await r.worker.request('viewer.close', { viewerId: id }), {
    ok: true,
    value: null
  })
  await r.clock.advance(1_000)
  assert.equal(agentPosts(r).length, 1)
})

test('displacing a viewer stops its waiting agent list', async () => {
  const { r, fake } = await startViewerRig()
  rig = r
  const { call } = await openOk(r, fake, 'v1', { panel: 'panel' })
  call.onData(agentRecord(1))
  await r.clock.advance(0)
  call.onData(agentRecord(2))
  await r.clock.advance(0)
  await openOk(r, fake, 'v2', { panel: 'tab', takeOver: true })
  await r.clock.advance(1_000)
  assert.equal(agentPosts(r).length, 1)
  assert.equal(agentPosts(r)[0]!.payload.viewerId, 'v1')
})

test('losing the daemon stops the waiting agent list', async () => {
  const { r, fake } = await startViewerRig()
  rig = r
  const { call } = await openOk(r, fake, 'v1', { panel: 'panel' })
  call.onData(agentRecord(1))
  await r.clock.advance(0)
  call.onData(agentRecord(2))
  await r.clock.advance(0)
  r.spawner.children[0]!.child.close(1)
  await until(
    () => r.worker.posts.some((post) => post.event === 'viewer.ended'),
    (found) => found
  )
  await r.clock.advance(1_000)
  assert.equal(agentPosts(r).length, 1)
})

test('deactivate stops the waiting agent list and posts nothing after it', async () => {
  const { r, fake } = await startViewerRig()
  rig = r
  const { call } = await openOk(r, fake, 'v1', { panel: 'panel' })
  call.onData(agentRecord(1))
  await r.clock.advance(0)
  call.onData(agentRecord(2))
  await r.clock.advance(0)
  await r.worker.deactivate()
  await r.clock.advance(1_000)
  assert.equal(agentPosts(r).length, 1)
  assert.equal(r.worker.posts.filter((post) => post.event === 'viewer.ended').length, 0)
  await r.daemon.close()
  rig = null
})
