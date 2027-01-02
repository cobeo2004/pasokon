// When typing that was lost is said, and when it stops being said.

import { assert, test } from 'orca/testing'
import type { InputEvent } from '../../../protocol.ts'
import { done, fail } from '../../core/result.ts'
import { settle } from '../../testing/fake-clock.ts'
import { humanLease } from '../../testing/snapshots.ts'
import { keysSent, keyPress, rateLimit, rig } from '../../testing/surface-rig.ts'

test('typing lost because a hand back failed after a long rate limit is said, and stays said', async () => {
  const r = rig()
  await r.control()
  r.answers['viewer.input'] = rateLimit(5000)
  r.surface.keyDown(keyPress('KeyA'))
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
  r.surface.keyDown(keyPress('KeyB'))
  await r.clock.advance(500)
  assert.equal(r.surface.inputError, null, 'until something the person does gets there')
})

test('a failed hand back that lost no typing says nothing of input', async () => {
  const r = rig()
  await r.control()
  r.surface.keyDown(keyPress('ShiftLeft'))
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
  r.surface.keyDown(keyPress('KeyA'))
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
  r.surface.keyDown(keyPress('KeyA'))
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

const broken = () => fail('backend_failed', 'The computer did not answer.')
const fine = () => done(null)

/** Types `code`, and answers once its batch and whatever follows at once have been answered. */
async function type(r: ReturnType<typeof rig>, code: string, answer: () => unknown) {
  r.answers['viewer.input'] = answer
  r.surface.keyDown(keyPress(code))
  r.surface.keyUp(keyPress(code))
  await settle()
  r.answers['viewer.input'] = fine
  await r.clock.advance(100)
}

/** A surface in control, one key of which has just been lost. */
async function lostOne() {
  const r = rig()
  await r.control()
  await type(r, 'KeyA', broken)
  assert.notEqual(r.surface.inputError, null)
  return r
}

/** The message is there `ms` from now less a moment, and gone a moment later, which is told. */
async function goesAfter(r: ReturnType<typeof rig>, ms: number) {
  await r.clock.advance(ms - 1)
  assert.notEqual(r.surface.inputError, null, 'still shown')
  const told = r.changes()
  await r.clock.advance(1)
  assert.equal(r.surface.inputError, null)
  assert.ok(r.changes() > told, 'and the views are told')
}

test('what was lost is said for 3 s, though what is typed next gets there at once', async () => {
  const r = await lostOne() // 100 ms ago
  await type(r, 'KeyB', fine)
  assert.equal(keysSent(r).includes('KeyB+'), true, 'input is not held up')
  await goesAfter(r, 3000 - 200)
})

test('typing that gets through after 3 s takes the message away at once', async () => {
  const r = await lostOne()
  await r.clock.advance(2900)
  await type(r, 'KeyB', fine)
  assert.equal(r.surface.inputError, null)
})

test('a key lost while the message is up starts the 3 s again', async () => {
  const r = await lostOne()
  await type(r, 'KeyB', fine) // would take the first away at 3 s
  await r.clock.advance(1800)
  await type(r, 'KeyC', broken) // 2 s after the first
  await type(r, 'KeyD', fine)
  await goesAfter(r, 3000 - 200)
})

test('typing dropped by a hand back that fails starts the 3 s again', async () => {
  const r = await lostOne()
  await type(r, 'KeyB', fine)
  r.answers['viewer.input'] = rateLimit(5000)
  r.surface.keyDown(keyPress('KeyC'))
  await settle()
  r.answers['viewer.input'] = fine
  r.answers['lease.handBack'] = broken
  r.surface.keyDown(keyPress('KeyD')) // waits behind the refusal, and is dropped
  const back = r.surface.handBack('')
  await r.clock.advance(2000) // given up on within 3 s of the first loss, so dropped and said
  assert.equal((await back).ok, false)
  await r.clock.advance(1500)
  assert.notEqual(r.surface.inputError, null, 'only what gets there after it takes it away')
})

test('movement lost once the typing was made good is taken away by a move, as before', async () => {
  const r = await lostOne()
  await type(r, 'KeyB', fine)
  r.answers['viewer.input'] = broken
  r.surface.pointer(move)
  await r.clock.advance(200) // the move fails 100 ms or so after the first loss
  r.answers['viewer.input'] = fine
  r.surface.pointer(move)
  await r.clock.advance(3000)
  assert.equal(r.surface.inputError, null)
})

test('a new lease takes the message away at once, and the wait goes with it', async () => {
  const r = await lostOne()
  await type(r, 'KeyB', fine)
  r.change('app', { lease: humanLease(9) })
  r.post()
  assert.equal(r.surface.inputError, null)
  await type(r, 'KeyC', broken) // under the new lease
  await r.clock.advance(5000)
  assert.notEqual(r.surface.inputError, null, 'the old wait takes nothing away')
})

test('closing the surface takes the message away and leaves no wait behind', async () => {
  const r = await lostOne()
  await type(r, 'KeyB', fine)
  r.surface.dispose()
  assert.equal(r.surface.inputError, null)
  assert.equal(r.clock.pending(), 0)
})
