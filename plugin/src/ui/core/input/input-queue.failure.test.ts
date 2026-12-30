import { assert, test } from 'orca/testing'
import type { InputEvent } from '../../../protocol.ts'
import { settle } from '../../testing/fake-clock.ts'
import { key, press } from '../../testing/input.ts'
import { kinds, rig } from '../../testing/queue-rig.ts'
import { fail } from '../result.ts'

test('stale_lease drops the queue and what is held, and says nothing', async () => {
  const r = rig()
  r.push(press(true))
  await settle()
  r.push(key('KeyA', true))
  await r.answer(fail('stale_lease', 'moved on'))
  r.queue.releaseAll()
  await r.clock.advance(5000)
  assert.equal(r.sent.length, 1)
  assert.deepEqual(r.reports, [])
  r.push(key('KeyB', true))
  await settle()
  assert.deepEqual(kinds(r.sent[1]!), ['KeyB+'])
})

/** Both ways a send can fail for a reason other than the lease, the viewer or the rate limit. */
const failures = [
  ['backend_failed', (r: ReturnType<typeof rig>) => r.answer(fail('backend_failed', 'The desktop did not answer.'))],
  ['a thrown timeout', (r: ReturnType<typeof rig>) => r.refuse(Object.assign(new Error('gone'), { code: 'timeout' }))]
] as const

const downs = (batch: InputEvent[]) => batch.filter((e) => (e.kind === 'key' || e.kind === 'button') && e.down)

for (const [name, failNow] of failures) {
  test(`after ${name} the queue is dropped, what the Space may hold is let go, and it is said once`, async () => {
    const r = rig()
    r.push(key('ShiftLeft', true))
    await settle()
    await r.answer()
    r.push(press(true, 0.2))
    await settle()
    r.push(key('KeyA', true)) // waits behind the press, so the Space never had it
    await failNow(r)
    assert.equal(r.reports.length, 1)
    assert.equal(r.reports[0]!.code, 'backend_failed')
    assert.deepEqual(kinds(r.sent[2]!), ['button', 'ShiftLeft-'], 'newest first')
    assert.deepEqual(downs(r.sent[2]!), [])
    await r.answer()
    r.queue.releaseAll()
    await r.clock.advance(5000)
    assert.equal(r.sent.length, 3, 'nothing is left to release')
  })

  test(`an up that fails with ${name} is sent again`, async () => {
    const r = rig()
    r.push(key('ShiftLeft', true))
    await settle()
    await r.answer()
    r.push(key('ShiftLeft', false))
    await settle()
    await failNow(r)
    assert.deepEqual(kinds(r.sent[2]!), ['ShiftLeft-'])
  })

  test(`when the releases fail with ${name} too, they go again each second, five times, then wait for blur and hand back`, async () => {
    const r = rig()
    r.push(key('ShiftLeft', true))
    await settle()
    await r.answer()
    r.push(key('KeyA', true))
    await settle()
    await failNow(r) // the typing
    await failNow(r) // the releases, sent at once
    for (let i = 0; i < 5; i++) {
      await r.clock.advance(999)
      assert.equal(r.sent.length, 3 + i)
      await r.clock.advance(1)
      assert.deepEqual(kinds(r.sent[3 + i]!), ['KeyA-', 'ShiftLeft-'])
      await failNow(r)
    }
    await r.clock.advance(60_000)
    assert.equal(r.sent.length, 8, 'no more after the fifth')
    r.queue.releaseAll() // blur
    await settle()
    assert.deepEqual(kinds(r.sent[8]!), ['KeyA-', 'ShiftLeft-'])
    await failNow(r)
    await r.clock.advance(60_000)
    assert.equal(r.sent.length, 9)
    r.queue.releaseAll() // hand back
    await settle()
    await r.answer()
    r.queue.releaseAll()
    await r.clock.advance(5000)
    assert.equal(r.sent.length, 10, 'nothing is left')
    assert.equal(r.reports.length, 1)
  })
}

test('typing dropped behind a release that fails is said too', async () => {
  const r = rig()
  r.push(key('ShiftLeft', true))
  await settle()
  await r.answer(fail('backend_failed', 'no')) // releases go out
  await r.clock.advance(0)
  r.push(key('KeyB', true)) // waits behind them
  await r.answer(fail('backend_failed', 'no'))
  assert.equal(r.reports.length, 2)
})

test('a failure after a later success is said again', async () => {
  const r = rig()
  r.push(key('KeyA', true))
  await settle()
  await r.answer(fail('backend_failed', 'no'))
  await r.answer() // the release
  r.push(key('KeyB', true))
  await settle()
  await r.answer(fail('backend_failed', 'no'))
  assert.equal(r.reports.length, 2)
})

test('viewer_gone forgets what is held: the worker let go when the viewer ended', async () => {
  const r = rig()
  r.push(press(true))
  await settle()
  await r.answer(fail('viewer_gone', 'gone'))
  r.queue.releaseAll()
  await r.clock.advance(5000)
  assert.equal(r.sent.length, 1)
  assert.equal(r.reports.length, 1)
})
