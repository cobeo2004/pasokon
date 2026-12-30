import { assert, test } from 'orca/testing'
import type { Result, Snapshot } from '../../../protocol.ts'
import { settle } from '../../testing/fake-clock.ts'
import { deferred, rig, shown } from '../../testing/viewer-rig.ts'
import { done, fail } from '../result.ts'

test('a viewer that timed out reopens, once visible', async () => {
  const r = rig()
  await r.open()
  await r.picture(1)
  await r.ended('timed_out')
  assert.equal(r.opens(), 2)

  r.client.setVisible(false)
  await r.ended('timed_out')
  await r.clock.advance(60_000)
  assert.equal(r.opens(), 2)
  assert.equal(r.state().kind, 'ended')
  r.client.setVisible(true)
  await settle()
  assert.equal(r.opens(), 3)
})

test('a refused open and a failed stream count as failures', async () => {
  const refused = rig()
  refused.answers['viewer.open'] = () => fail('backend_failed', 'The stream did not start.')
  await refused.open()
  assert.equal(refused.opens(), 2)
  assert.deepEqual(refused.state(), { kind: 'failed', spaceId: 'app', message: 'The stream did not start.' })

  const thrown = rig()
  thrown.answers['viewer.open'] = () => Promise.reject(new Error('boom'))
  await thrown.open()
  assert.equal(thrown.opens(), 2)
  assert.equal(thrown.state().kind, 'failed')

  const broken = rig()
  await broken.open()
  await broken.ended('stream_failed')
  assert.equal(broken.opens(), 2)
  await broken.ended('stream_failed')
  assert.deepEqual(broken.state(), { kind: 'failed', spaceId: 'app', message: 'ended: stream_failed' })
  assert.equal(broken.opens(), 2)
})

test('a rate limited open is retried after the wait and is not a failure', async () => {
  const r = rig()
  let refusals = 3
  const open = r.answers['viewer.open']!
  r.answers['viewer.open'] = (input) =>
    refusals-- > 0 ? Promise.reject(Object.assign(new Error('slow down'), { code: 'rate_limited', retryAfterMs: 3000 })) : open(input)
  await r.open()
  await r.clock.advance(2999)
  assert.equal(r.opens(), 1)
  await r.clock.advance(6001)
  assert.equal(r.opens(), 4)
  assert.equal(r.state().kind, 'connecting')
  assert.equal(r.client.viewerId, 'v1')
})

test('a Space that stops and starts again reopens once', async () => {
  const r = rig()
  await r.see(shown(1))
  await r.open()
  await r.picture(1)
  await r.ended('space_stopped')
  assert.deepEqual(r.state(), { kind: 'ended', spaceId: 'app', why: 'space_stopped', message: 'ended: space_stopped' })
  await r.see(shown(1))
  assert.equal(r.opens(), 1, 'the Snapshot held when it ended is not news')
  await r.see(shown(2, 'stopped'))
  assert.equal(r.opens(), 1)
  await r.see(shown(3))
  assert.equal(r.opens(), 2)
  await r.see(shown(4))
  assert.equal(r.opens(), 2)
})

test('after the sidecar is lost it reopens once health is ok, whatever the rev', async () => {
  const r = rig()
  await r.see(shown(9000))
  await r.open()
  await r.ended('sidecar_lost')
  await r.see(shown(9001, 'running', 'blocked'))
  assert.equal(r.opens(), 1)
  await r.see(shown(5)) // the worker's clock was set back
  assert.equal(r.opens(), 2)
})

test('close forgets a reopen that was waiting', async () => {
  const r = rig()
  await r.see(shown(1))
  await r.open()
  r.client.setVisible(false)
  await r.ended('timed_out')
  r.client.close()
  r.client.setVisible(true)
  await settle()
  await r.open('app')
  await r.ended('space_stopped')
  r.client.close()
  await r.see(shown(2))
  assert.equal(r.opens(), 2)
})

for (const code of ['space_not_running', 'space_busy', 'not_ready'] as const) {
  test(`an open answered ${code} waits for a newer Snapshot with the Space running and health ok`, async () => {
    const r = rig()
    await r.see(shown(1))
    r.answers['viewer.open'] = () => fail(code, 'Not yet.')
    await r.open()
    assert.equal(r.opens(), 1)
    assert.deepEqual(r.state(), { kind: 'failed', spaceId: 'app', message: 'Not yet.' })
    await r.see(shown(1))
    await r.clock.advance(60_000)
    await r.see(shown(2, 'stopped'))
    await r.see(shown(3, 'running', 'blocked'))
    assert.equal(r.opens(), 1)
    r.answers['viewer.open'] = () => done({ viewerId: 'v2' })
    await r.see(shown(4))
    assert.equal(r.opens(), 2)
    assert.equal(r.client.viewerId, 'v2')
  })
}

test('a running Snapshot that lands while the open is in flight causes the reopen', async () => {
  const r = rig()
  await r.see(shown(1))
  const slow = deferred<Result<{ viewerId: string }>>()
  r.answers['viewer.open'] = () => slow.promise
  await r.open()
  await r.see(shown(2))
  r.answers['viewer.open'] = () => done({ viewerId: 'v2' })
  slow.resolve(fail('space_not_running', 'Not yet.'))
  await settle()
  assert.equal(r.opens(), 2)
  assert.equal(r.client.viewerId, 'v2')
})

test('a fast rising rev reopens a refused viewer at most once every 2 s', async () => {
  const r = rig()
  await r.see(shown(1))
  r.answers['viewer.open'] = () => fail('not_ready', 'Not yet.')
  await r.open()
  for (let rev = 2; rev <= 100; rev++) {
    await r.see(shown(rev))
    await r.clock.advance(100) // 9.9 s in all
  }
  assert.equal(r.opens(), 1 + 5, 'the first, then at 0, 2, 4, 6 and 8 s')
  await r.clock.advance(100)
  assert.equal(r.opens(), 7, 'the last newer Snapshot is not forgotten')
  await r.clock.advance(60_000)
  assert.equal(r.opens(), 7, 'and nothing newer came, so nothing more')
})
