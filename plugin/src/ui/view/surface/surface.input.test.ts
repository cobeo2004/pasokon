// What reaches the Space: nothing before the lease, nothing late, and what is held let go.

import { assert, test } from 'orca/testing'
import { done, fail } from '../../core/result.ts'
import { settle } from '../../testing/fake-clock.ts'
import { after, hold, keysSent, keyPress, rateLimit, rateLimited, rig, sentAfterHandBack } from '../../testing/surface-rig.ts'
import { agentLease, humanLease } from '../../testing/snapshots.ts'

test('nothing is sent until the lease is held, and each call carries its epoch and a 5 s timeout', async () => {
  const r = rig()
  await settle()
  await r.picture()
  r.surface.keyDown(keyPress('KeyA'))
  r.surface.pointer({ kind: 'move', x: 0.5, y: 0.5, mods: [] })
  await r.clock.advance(1000)
  assert.deepEqual(r.sent('viewer.input'), [])
  await r.control()
  r.surface.keyDown(keyPress('KeyA'))
  r.surface.keyUp(keyPress('KeyA'))
  await r.clock.advance(1000)
  assert.deepEqual(r.typed(), ['KeyA+', 'KeyA-'])
  assert.deepEqual(r.sent('viewer.input')[0], {
    viewerId: 'v1',
    epoch: 2,
    events: [{ kind: 'key', key: 'KeyA', code: 'KeyA', down: true, repeat: false, mods: [] }]
  })
  assert.deepEqual(r.calls.find((call) => call.name === 'viewer.input')!.options, { timeoutMs: 5000 })
})

test('an Enter waiting on the rate limit is not sent under a later epoch', async () => {
  const r = rig()
  await r.control()
  r.answers['viewer.input'] = rateLimited
  r.surface.keyDown(keyPress('Enter'))
  await r.clock.advance(1000)
  r.answers['viewer.input'] = () => done(null)
  r.change('app', { lease: humanLease(4) }) // handed back and taken again elsewhere
  r.post()
  await r.clock.advance(5000)
  await r.picture()
  await r.clock.advance(5000)
  assert.equal(r.sent('viewer.input').length, 1)
})

test('an Enter waiting on the rate limit is not sent to a later viewer', async () => {
  const r = rig()
  await r.control()
  r.answers['viewer.input'] = rateLimited
  r.surface.keyDown(keyPress('Enter'))
  await r.clock.advance(1000)
  r.answers['viewer.input'] = () => done(null)
  await r.ended('timed_out') // reopens at once
  await r.picture()
  await r.clock.advance(8000)
  assert.equal(r.sent('viewer.input').length, 1)
})

test('a failed send is shown until input works again or the lease moves', async () => {
  const r = rig()
  await r.control()
  const broken = () => fail('backend_failed', 'The computer did not answer.')
  r.answers['viewer.input'] = broken
  r.surface.keyDown(keyPress('KeyA'))
  await r.clock.advance(500)
  assert.equal(r.surface.inputError, 'The computer did not answer.')
  r.answers['viewer.input'] = () => done(null)
  r.surface.keyDown(keyPress('KeyB'))
  await r.clock.advance(500)
  assert.equal(r.surface.inputError, 'The computer did not answer.', 'it stays long enough to be read')
  await r.clock.advance(2000)
  assert.equal(r.surface.inputError, null)
  r.answers['viewer.input'] = broken
  r.surface.keyDown(keyPress('KeyC'))
  await r.clock.advance(500)
  r.change('app', { lease: agentLease(3) })
  r.post()
  assert.equal(r.surface.inputError, null)
})

test('what is held through a short loss of contact is let go when it returns', async () => {
  const r = rig()
  await r.control()
  hold(r)
  await r.clock.advance(500)
  const get = r.answers['state.get']!
  r.answers['state.get'] = () => Promise.reject(new Error('gone'))
  await r.surface.store.refresh()
  await settle()
  assert.equal(r.surface.store.lost, true)
  r.surface.releaseAll() // the window loses focus meanwhile: nothing can go yet
  await r.clock.advance(500)
  assert.deepEqual(keysSent(r), ['ShiftLeft+', 'left+'])
  r.answers['state.get'] = get
  await r.clock.advance(1000)
  assert.equal(r.surface.store.lost, false)
  assert.deepEqual(keysSent(r), ['ShiftLeft+', 'left+', 'left-', 'ShiftLeft-'])
})

test('a new lease or viewer met while contact is lost still clears what is held', async () => {
  for (const moved of ['lease', 'viewer']) {
    const r = rig()
    await r.control()
    hold(r)
    await r.clock.advance(500)
    const get = r.answers['state.get']!
    r.answers['state.get'] = () => Promise.reject(new Error('gone'))
    await r.surface.store.refresh()
    await settle()
    if (moved === 'lease') {
      r.change('app', { lease: humanLease(9) })
      r.post()
    } else await r.ended('timed_out')
    r.answers['state.get'] = get
    await r.clock.advance(1000)
    await r.picture()
    assert.deepEqual(keysSent(r), ['ShiftLeft+', 'left+'], moved)
  }
})

test('nothing goes to a Space that is not running, and what it holds is let go when it runs again', async () => {
  const r = rig()
  await r.control()
  hold(r)
  await r.clock.advance(500)
  r.change('app', { status: { kind: 'busy', op: 'starting' } })
  r.post()
  assert.equal(r.surface.controlling, false)
  r.surface.keyDown(keyPress('KeyA'))
  r.surface.releaseAll()
  await r.clock.advance(500)
  assert.deepEqual(keysSent(r), ['ShiftLeft+', 'left+'])
  r.change('app', { status: { kind: 'running' } })
  r.post()
  await r.clock.advance(500)
  assert.deepEqual(keysSent(r), ['ShiftLeft+', 'left+', 'left-', 'ShiftLeft-'])
})

test('nothing leaves once the hand back is asked for, though the queue did not drain; a failed one pays', async () => {
  const r = rig()
  await r.control()
  r.surface.keyDown(keyPress('ShiftLeft'))
  await r.clock.advance(500)
  r.answers['viewer.input'] = rateLimit(5000)
  r.surface.keyDown(keyPress('KeyA'))
  r.answers['lease.handBack'] = () => after(r, 8000, () => fail('backend_failed', 'The computer did not answer.'))
  const back = r.surface.handBack('')
  await r.clock.advance(2000)
  assert.equal(r.sent('lease.handBack').length, 1)
  r.answers['viewer.input'] = () => done(null)
  r.surface.releaseAll() // the window loses focus while the answer is awaited
  await r.clock.advance(4000)
  await r.picture() // or a silent picture is opened again, and a new viewer owes nothing
  await r.clock.advance(3900)
  assert.equal(sentAfterHandBack(r), 0)
  await r.clock.advance(200)
  assert.equal((await back).ok, false)
  await settle()
  assert.deepEqual(keysSent(r).slice(-2), ['KeyA-', 'ShiftLeft-'])
})

test('a release still being retried does not go out after the hand back is asked for', async () => {
  const r = rig()
  await r.control()
  r.surface.keyDown(keyPress('ShiftLeft'))
  await r.clock.advance(500)
  r.answers['viewer.input'] = () => fail('backend_failed', 'The link dropped.')
  r.answers['lease.handBack'] = () => after(r, 4000, () => done({ lease: agentLease(3) }))
  const back = r.surface.handBack('')
  await r.clock.advance(5000)
  assert.equal((await back).ok, true)
  assert.equal(sentAfterHandBack(r), 0)
})
