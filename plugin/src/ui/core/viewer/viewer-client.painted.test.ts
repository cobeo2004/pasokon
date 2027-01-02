// A viewer is live once a picture of it is on the canvas, not when a frame for it arrives.

import { assert, test } from 'orca/testing'
import { done } from '../result.ts'
import { settle } from '../../testing/fake-clock.ts'
import { frame } from '../../testing/frames.ts'
import { deferred, rig, type Rig } from '../../testing/viewer-rig.ts'

/** A frame that nothing has painted yet. */
async function arrive(r: Rig, seq = 1) {
  r.client.frame(frame(seq, { viewerId: r.client.viewerId!, key: true }))
  await settle()
}

test('a frame not yet painted leaves it connecting; painted once it is live, and no more is said', async () => {
  const r = rig()
  await r.open()
  await arrive(r)
  assert.deepEqual(r.drawn, [1])
  assert.equal(r.state().kind, 'connecting')
  r.client.painted()
  assert.deepEqual(r.state(), { kind: 'live', spaceId: 'app' })
  const told = r.states.length
  r.client.painted()
  await arrive(r, 2)
  assert.equal(r.states.length, told)
})

test('a paint with no viewer, or with one that has no id yet, changes nothing', async () => {
  const r = rig()
  r.client.painted()
  assert.equal(r.state().kind, 'closed')
  const answer = deferred()
  r.answers['viewer.open'] = () => answer.promise
  await r.open()
  r.client.painted()
  assert.equal(r.state().kind, 'connecting')
  answer.resolve(done({ viewerId: 'v1' }))
  await settle()
  assert.equal(r.state().kind, 'connecting')
})

test('a paint after the viewer ended changes nothing', async () => {
  const r = rig()
  await r.open()
  await arrive(r)
  await r.ended('displaced')
  r.client.painted()
  assert.equal(r.state().kind, 'ended')
})

test('a picture that is read and never painted stays connecting, and is not reopened', async () => {
  const r = rig()
  await r.open()
  for (let seq = 1; seq <= 30; seq++) {
    await arrive(r, seq)
    r.client.decoded()
    await r.clock.advance(2_000)
  }
  assert.equal(r.opens(), 1)
  assert.equal(r.state().kind, 'connecting')
})
