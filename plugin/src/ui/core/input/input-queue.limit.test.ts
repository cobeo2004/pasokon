// A rate limit's wait holds for everything, whatever becomes of what was refused.

import { assert, test } from 'orca/testing'
import { settle } from '../../testing/fake-clock.ts'
import { key } from '../../testing/input.ts'
import { kinds, rateLimited, rig } from '../../testing/queue-rig.ts'

const down = key('ShiftLeft', true)
const up = key('ShiftLeft', false)

/** A queue with Shift down on the Space and its release on the way. */
async function releasing() {
  const r = rig()
  r.push(down)
  await r.answer()
  r.push(up)
  await settle()
  r.sent.length = 0
  return r
}

/** Nothing goes for `ms`, then one batch of the Shift release, and no more after it. */
async function releasedAfter(r: Awaited<ReturnType<typeof releasing>>, ms: number) {
  await r.clock.advance(ms - 1)
  assert.deepEqual(r.sent, [], 'nothing before the wait ends')
  await r.clock.advance(1)
  assert.deepEqual(r.sent.map(kinds), [['ShiftLeft-']])
  await r.answer()
  await r.clock.advance(10_000)
  assert.equal(r.sent.length, 1)
}

test('a pause does not end the wait: what is let go after it goes once the wait is over', async () => {
  const r = await releasing()
  await r.refuse(rateLimited(3000))
  r.queue.pause()
  r.queue.releaseAll()
  await releasedAfter(r, 3000)
})

test('an answer that comes after a pause starts a wait too', async () => {
  const r = await releasing()
  r.queue.pause()
  await r.refuse(rateLimited(3000))
  r.queue.releaseAll()
  await releasedAfter(r, 3000)
})

for (const [name, answered] of [
  ['before', false],
  ['after', true]
] as const) {
  test(`a clear ${name} the answer does not end the wait either`, async () => {
    const r = await releasing()
    if (answered) await r.refuse(rateLimited(3000))
    r.queue.clear()
    if (!answered) await r.refuse(rateLimited(3000))
    r.push(key('KeyA', true))
    await r.clock.advance(2999)
    assert.deepEqual(r.sent, [])
    await r.clock.advance(1)
    assert.deepEqual(r.sent.map(kinds), [['KeyA+']])
  })
}

test('a refusal that names no wait holds what comes next for a second', async () => {
  const r = await releasing()
  await r.refuse(Object.assign(new Error('slow down'), { code: 'rate_limited' }))
  r.queue.pause()
  r.queue.releaseAll()
  await releasedAfter(r, 1000)
})
