import { assert, test } from 'orca/testing'
import { settle } from '../../testing/fake-clock.ts'
import { click, key, move, press } from '../../testing/input.ts'
import { kinds, rateLimited, rig } from '../../testing/queue-rig.ts'
import { fail } from '../result.ts'

test('releaseAll sends an up for everything held, newest first and at the last position', async () => {
  const r = rig()
  r.push(key('ShiftLeft', true))
  await settle()
  r.push(press(true, 0.1), key('KeyA', true), key('KeyA', true), move(0.8))
  r.queue.releaseAll()
  r.queue.releaseAll()
  await r.answer()
  assert.deepEqual(r.sent[1]!.slice(-3), [
    { kind: 'key', key: 'KeyA', code: 'KeyA', down: false, repeat: false, mods: [] },
    { kind: 'button', button: 'left', down: false, x: 0.8, y: 0.8, mods: [] },
    { kind: 'key', key: 'ShiftLeft', code: 'ShiftLeft', down: false, repeat: false, mods: [] }
  ])
})

test('what was already released is not released again', async () => {
  const r = rig()
  r.push(...click(), key('KeyA', true), key('KeyA', false))
  await r.answer()
  await r.answer()
  r.queue.releaseAll()
  await r.clock.advance(5000)
  assert.equal(r.sent.flat().length, 4)
})

test('clear drops everything, and the outcome of the old call is ignored', async () => {
  const r = rig()
  r.push(press(true))
  await settle()
  r.push(key('KeyA', true))
  r.queue.clear()
  r.push(key('KeyB', true))
  await settle()
  assert.equal(r.sent.length, 1, 'still one call at a time')
  await r.answer(fail('backend_failed', 'too late'))
  assert.deepEqual(r.reports, [])
  assert.deepEqual(kinds(r.sent[1]!), ['KeyB+'])
})

test('clear cancels a waiting resend', async () => {
  const r = rig()
  r.push(key('KeyA', true))
  await settle()
  await r.refuse(rateLimited(1000))
  r.queue.clear()
  await r.clock.advance(5000)
  assert.equal(r.sent.length, 1)
})

test('drain resolves when everything has been answered', async () => {
  const r = rig()
  await r.queue.drain()
  r.push(key('KeyA', true))
  await settle()
  r.push(key('KeyA', false))
  let drained = false
  void r.queue.drain().then(() => (drained = true))
  await r.answer()
  assert.equal(drained, false)
  await r.answer()
  assert.equal(drained, true)
  assert.equal(r.clock.pending(), 0, 'no timer left behind')
})

test('drain rejects after 2 s', async () => {
  const r = rig()
  r.push(key('KeyA', true))
  let outcome = 'waiting'
  void r.queue.drain().then(
    () => (outcome = 'resolved'),
    () => (outcome = 'rejected')
  )
  await r.clock.advance(1999)
  assert.equal(outcome, 'waiting')
  await r.clock.advance(1)
  assert.equal(outcome, 'rejected')
})
