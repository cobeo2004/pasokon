import { assert, test } from 'orca/testing'
import type { AgentAction } from '../../../protocol.ts'
import { settle } from '../../testing/fake-clock.ts'
import { rig } from '../../testing/surface-rig.ts'

const click: AgentAction = { seq: 1, at: 1000, kind: 'click', x: 0.5, y: 0.5 }

/** A surface with a live picture from viewer `v1`, and what reaches a listener. */
async function watching() {
  const r = rig()
  await settle()
  await r.picture()
  const got: AgentAction[][] = []
  const off = r.surface.onAgent((actions) => got.push(actions))
  return { r, got, off, post: (viewerId: string, actions = [click]) => r.agent(viewerId, actions) }
}

test('the actions for the viewer on show are passed on, an empty list too', async () => {
  const { got, post } = await watching()
  post('v1')
  post('v1', [])
  assert.deepEqual(got, [[click], []])
})

test('actions for another viewer are not', async () => {
  const { got, post } = await watching()
  post('v9')
  assert.deepEqual(got, [])
})

test('actions for a viewer that was replaced are not', async () => {
  const { r, got, post } = await watching()
  r.surface.showHere()
  await settle()
  post('v1')
  assert.deepEqual(got, [])
  post('v2')
  assert.equal(got.length, 1)
})

test('nothing is passed on before there is a viewer', async () => {
  const r = rig()
  const got: AgentAction[][] = []
  r.surface.onAgent((actions) => got.push(actions))
  r.agent('v1', [click])
  assert.deepEqual(got, [])
})

test('nothing is passed on while the page is hidden, and nothing is kept for later', async () => {
  const { r, got, post } = await watching()
  r.document.visibilityState = 'hidden'
  post('v1')
  r.document.visibilityState = 'visible'
  for (const run of r.listeners.get('visibilitychange')!) run()
  await settle()
  assert.deepEqual(got, [])
})

test('a listener that has left hears no more, and a disposed surface has none', async () => {
  const left = await watching()
  left.off()
  left.post('v1')
  assert.deepEqual(left.got, [])

  const gone = await watching()
  gone.r.surface.dispose()
  assert.equal(gone.r.posted('viewer.agent'), false, 'it no longer listens to Orca')
  assert.deepEqual(gone.got, [])
})
