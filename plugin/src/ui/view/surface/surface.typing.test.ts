// When typing that was lost is said, and when it stops being said.

import { assert, test } from 'orca/testing'
import type { InputEvent } from '../../../protocol.ts'
import { done, fail } from '../../core/result.ts'
import { keysSent, press, rateLimit, rig } from '../../testing/surface-rig.ts'

test('typing lost because a hand back failed after a long rate limit is said, and stays said', async () => {
  const r = rig()
  await r.control()
  r.answers['viewer.input'] = rateLimit(5000)
  r.surface.keyDown(press('KeyA'))
  await r.clock.advance(100)
  r.answers['lease.handBack'] = () => fail('backend_failed', 'The computer did not answer.')
  const back = r.surface.handBack('')
  r.answers['viewer.input'] = () => done(null)
  await r.clock.advance(2000)
  assert.equal((await back).ok, false)
  await r.clock.advance(1000)
  assert.deepEqual(keysSent(r), ['KeyA+'], 'nothing goes inside the wait')
  await r.clock.advance(2000)
  assert.deepEqual(keysSent(r).slice(-1), ['KeyA-'], 'what is owed went')
  assert.equal(r.surface.inputError, 'Something went wrong with this computer.', 'and a release getting through says nothing')
  r.surface.keyDown(press('KeyB'))
  await r.clock.advance(500)
  assert.equal(r.surface.inputError, null, 'until something the person does gets there')
})

test('a failed hand back that lost no typing says nothing of input', async () => {
  const r = rig()
  await r.control()
  r.surface.keyDown(press('ShiftLeft'))
  await r.clock.advance(500)
  r.answers['lease.handBack'] = () => fail('backend_failed', 'The computer did not answer.')
  await r.surface.handBack('')
  await r.clock.advance(500)
  assert.equal(r.surface.inputError, null)
})

const move: InputEvent = { kind: 'move', x: 0.5, y: 0.5, mods: [] }
const unanswered = () => fail('backend_failed', 'The computer did not answer.')

test('a move lost after typing was lost keeps the message, and a move that gets through does not clear it', async () => {
  const r = rig()
  await r.control()
  let broken = true
  r.answers['viewer.input'] = () => (broken ? unanswered() : done(null))
  r.surface.keyDown(press('KeyA'))
  await r.clock.advance(100) // the typing fails, and so do the releases it owes
  broken = false
  await r.clock.advance(5000)
  assert.equal(r.surface.inputError, 'The computer did not answer.')
  broken = true
  r.surface.pointer(move)
  await r.clock.advance(500)
  broken = false
  r.surface.pointer(move)
  await r.clock.advance(500)
  assert.equal(r.surface.inputError, 'The computer did not answer.', 'what was lost is still lost')
})

test('a hand back that fails having dropped typing says so through a move, though only movement was lost before', async () => {
  const r = rig()
  await r.control()
  r.answers['viewer.input'] = unanswered
  r.surface.pointer(move)
  await r.clock.advance(100)
  assert.equal(r.surface.inputError, 'The computer did not answer.')
  r.answers['viewer.input'] = rateLimit(5000)
  r.surface.keyDown(press('KeyA'))
  await r.clock.advance(200)
  r.answers['lease.handBack'] = unanswered
  const back = r.surface.handBack('') // the key has not drained when it is dropped
  r.answers['viewer.input'] = () => done(null)
  await r.clock.advance(2000)
  assert.equal((await back).ok, false)
  await r.clock.advance(1000)
  r.surface.pointer(move)
  await r.clock.advance(2000) // past the wait
  assert.equal(keysSent(r).at(-1), 'move', 'the move got there')
  assert.equal(r.surface.inputError, 'Something went wrong with this computer.')
})
