import { assert, test } from 'orca/testing'
import type { Result } from '../../../protocol.ts'
import { settle } from '../../testing/fake-clock.ts'
import { deferred, rig, shown, tookOver, type Rig } from '../../testing/viewer-rig.ts'
import { done, fail } from '../result.ts'

const reopens: [string, (r: Rig) => Promise<void>][] = [
  ['silence', (r) => r.clock.advance(10_000)],
  ['a failed stream', (r) => r.ended('stream_failed')],
  ['a time out', (r) => r.ended('timed_out')],
  [
    'a time out while hidden, once visible',
    async (r) => {
      r.client.setVisible(false)
      await r.ended('timed_out')
      r.client.setVisible(true)
      await settle()
    }
  ],
  [
    'a viewer the worker no longer knows',
    async (r) => {
      r.answers['viewer.heartbeat'] = () => ({ rev: 1, viewer: 'gone' })
      await r.clock.advance(2000)
    }
  ],
  [
    'the Space stopping and starting',
    async (r) => {
      await r.ended('space_stopped')
      await r.see(shown(2))
    }
  ],
  [
    'the sidecar coming back',
    async (r) => {
      await r.ended('sidecar_lost')
      await r.see(shown(2))
    }
  ]
]

for (const [name, happen] of reopens) {
  test(`a reopen after ${name} does not take over`, async () => {
    const r = rig()
    await r.see(shown(1))
    await r.open()
    await happen(r)
    assert.deepEqual(tookOver(r), [true, false])
  })
}

test('a reopen after a not-running answer does not take over', async () => {
  const r = rig()
  await r.see(shown(1))
  r.answers['viewer.open'] = () => fail('space_not_running', 'Not yet.')
  await r.open()
  r.answers['viewer.open'] = () => done({ viewerId: 'v2' })
  await r.see(shown(2))
  assert.deepEqual(tookOver(r), [true, false])
})

test('a rate limited retry asks as the open it retries asked', async () => {
  for (const takeOver of [true, false]) {
    const r = rig()
    let refusals = 2
    const open = r.answers['viewer.open']!
    const slow = Object.assign(new Error('slow down'), { code: 'rate_limited', retryAfterMs: 1000 })
    r.answers['viewer.open'] = (input) => (refusals-- > 0 ? Promise.reject(slow) : open(input))
    await r.open('app', takeOver)
    await r.clock.advance(2000)
    assert.deepEqual(tookOver(r), [takeOver, takeOver, takeOver])
  }
})

test('viewer_elsewhere is a displacement: no retry takes over, and it is not a second failure', async () => {
  const r = rig()
  await r.see(shown(1))
  await r.open()
  r.answers['viewer.open'] = () => fail('viewer_elsewhere', 'Showing elsewhere.')
  await r.clock.advance(10_000) // one failure, then the reopen is refused
  assert.deepEqual(r.state(), { kind: 'ended', spaceId: 'app', why: 'displaced', message: 'Showing elsewhere.' })
  r.client.setVisible(false)
  await r.clock.advance(60_000)
  r.client.setVisible(true)
  await r.see(shown(2))
  await r.clock.advance(60_000)
  assert.ok(tookOver(r).slice(1).every((takeOver) => !takeOver))
  assert.equal(r.state().kind, 'ended', 'not failed')
})

test('a second open while the first hangs goes live at once, and a late answer to the first is closed and ignored', async () => {
  for (const late of [done({ viewerId: 'v1' }), fail<{ viewerId: string }>('viewer_gone', 'Replaced.')]) {
    const r = rig()
    const slow = deferred<Result<{ viewerId: string }>>()
    r.answers['viewer.open'] = () => slow.promise
    await r.open('app', false)
    r.answers['viewer.open'] = () => done({ viewerId: 'v2' })
    await r.open('app', false)
    assert.equal(r.opens(), 2)
    await r.picture(1)
    assert.equal(r.state().kind, 'live')
    const changes = r.states.length
    slow.resolve(late)
    await settle()
    assert.deepEqual(r.sent('viewer.close'), late.ok ? [{ viewerId: 'v1' }] : [])
    assert.equal(r.client.viewerId, 'v2')
    assert.equal(r.states.length, changes)
    assert.equal(r.opens(), 2)
  }
})

test('an open a person asked for that fails is retried as asked, so one passing error does not lose it', async () => {
  const passing = [
    () => fail('backend_failed', 'Once.'),
    () => Promise.reject(Object.assign(new Error('broke'), { code: 'action_failed' }))
  ]
  for (const failure of passing) {
    for (const takeOver of [true, false]) {
      const r = rig()
      const open = r.answers['viewer.open']!
      r.answers['viewer.open'] = () => {
        r.answers['viewer.open'] = open
        return failure()
      }
      await r.open('app', takeOver)
      assert.deepEqual(tookOver(r), [takeOver, takeOver])
    }
  }
})

test('what a person asked for lasts 2 s from their press: a retry sent later does not take over', async () => {
  const failed = () => fail('backend_failed', 'no')
  const rejected = (code: string, retryAfterMs?: number) => () =>
    Promise.reject(Object.assign(new Error(code), { code, retryAfterMs }))
  const cases = [
    { what: 'a quick error', after: 0, answer: failed, asked: true },
    { what: 'an error after 8 s', after: 8000, answer: failed, asked: false },
    { what: 'a timeout', after: 10_000, answer: rejected('timeout'), asked: false },
    { what: 'a rate limit of 1 s', after: 0, answer: rejected('rate_limited', 1000), asked: true },
    { what: 'a rate limit of 5 s', after: 0, answer: rejected('rate_limited', 5000), asked: false },
    { what: 'viewer_gone at once', after: 0, answer: () => fail('viewer_gone', 'Replaced.'), asked: false }
  ]
  for (const { what, after, answer, asked } of cases) {
    const r = rig()
    const open = r.answers['viewer.open']!
    r.answers['viewer.open'] = () => {
      r.answers['viewer.open'] = open
      return new Promise((resolve) => r.clock.setTimer(() => resolve(answer()), after))
    }
    await r.open('app', true)
    await r.clock.advance(after + 6000)
    assert.deepEqual(tookOver(r), [true, asked], what)
  }
})

test('an open answered viewer_gone is retried without taking over: another surface may have it now', async () => {
  const r = rig()
  const open = r.answers['viewer.open']!
  r.answers['viewer.open'] = () => {
    r.answers['viewer.open'] = open
    return fail('viewer_gone', 'Replaced.')
  }
  await r.open('app', true)
  assert.deepEqual(tookOver(r), [true, false])
})
