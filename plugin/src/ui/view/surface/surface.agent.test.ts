import { assert, test } from 'orca/testing'
import { LIMITS, type AgentAction } from '../../../protocol.ts'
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

test('only the last of a post with too many are passed on', async () => {
  const { got, post } = await watching()
  const many = Array.from({ length: LIMITS.maxAgentActions + 4 }, (_, i) => ({ ...click, seq: i + 1 }))
  post('v1', many)
  assert.deepEqual(got, [many.slice(4)])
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

/** A still every 2 s for this long, as the idle profile sends, so the picture stays alive. */
async function stills(r: ReturnType<typeof rig>, ms: number) {
  for (let passed = 0; passed < ms; passed += 2000) {
    await r.picture()
    await r.clock.advance(2000)
  }
}
const profiles = (r: ReturnType<typeof rig>) => r.sent('viewer.setProfile').map((input) => input.profile)

test('a post with an action wakes an idle panel; an empty list and a dropped post do not', async () => {
  const { r, post } = await watching()
  await stills(r, 302_000)
  assert.deepEqual(profiles(r), ['idle'])
  post('v1', [])
  post('v9')
  r.document.visibilityState = 'hidden'
  post('v1')
  r.document.visibilityState = 'visible'
  await settle()
  assert.deepEqual(profiles(r), ['idle'])
  post('v1')
  await settle()
  assert.deepEqual(profiles(r), ['idle', 'panel'])
})

test('a hidden page stays idle while posts come in', async () => {
  const { r, post } = await watching()
  r.document.visibilityState = 'hidden'
  for (const run of r.listeners.get('visibilitychange')!) run()
  await r.clock.advance(2000)
  for (let i = 0; i < 3; i++) {
    post('v1')
    await r.clock.advance(2000)
  }
  assert.deepEqual(profiles(r), ['idle'])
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
