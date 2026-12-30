import { afterEach, assert, test } from 'orca/testing'
import { start, stopWorker } from './worker/rig.ts'

afterEach(stopWorker)

test('fixture.act goes offline: every request fails, heartbeats included, and nothing is posted until online', async () => {
  const f = await start()
  const viewerId = await f.open()
  await f.watch(viewerId, 500)
  assert.ok((await f.w.request('fixture.act', { do: 'offline' })).ok)
  const posted = f.w.posts.length
  await f.w.request('fixture.clear')
  for (const request of [
    () => f.state(),
    () => f.w.request('viewer.heartbeat', { viewerId, lastSeq: 0, needKey: false }),
    () => f.w.request('viewer.open', { spaceId: 'app', profile: 'panel', codecs: ['jpeg'], takeOver: true }),
    () => f.w.request('lease.take', { spaceId: 'app' })
  ])
    await assert.rejects(request(), (error) => String(error).includes('offline'))
  await f.clock.advance(20_000)
  assert.equal(f.w.posts.length, posted, 'neither pictures nor the end of one')
  assert.equal((await f.w.request('fixture.calls')).length, 4, 'what the UI tried is still listed')
  await f.w.request('fixture.act', { do: 'online' })
  assert.ok((await f.state()).rev)
})

test('the lease moves with take and hand back, and input needs its epoch', async () => {
  const f = await start()
  const viewerId = await f.open()
  const input = (epoch: number) => f.w.request('viewer.input', { viewerId, epoch, events: [] })
  const early = await input(1)
  assert.equal(!early.ok && early.error.code, 'stale_lease', 'not while an agent has it')
  const taken = await f.w.request('lease.take', { spaceId: 'app' })
  assert.ok(taken.ok && taken.value.lease.owner === 'human')
  const epoch = taken.value.lease.epoch
  assert.equal((await input(epoch)).ok, true)
  assert.equal((await input(epoch - 1)).ok, false)
  const stale = await f.w.request('lease.handBack', { spaceId: 'app', epoch: epoch - 1, note: '' })
  assert.equal(!stale.ok && stale.error.code, 'stale_lease')
  const back = await f.w.request('lease.handBack', { spaceId: 'app', epoch, note: 'done' })
  assert.ok(back.ok && back.value.lease.owner === 'agent' && back.value.lease.epoch === epoch + 1)
})

test('fixture.act makes input answer rate_limited or stale_lease', async () => {
  const f = await start()
  const viewerId = await f.open()
  const taken = await f.w.request('lease.take', { spaceId: 'app' })
  assert.ok(taken.ok)
  const input = () => f.w.request('viewer.input', { viewerId, epoch: taken.value.lease.epoch, events: [] })
  await f.w.request('fixture.act', { do: 'rate_limited' })
  await assert.rejects(input(), (error) => (error as { code?: string }).code === 'rate_limited')
  assert.equal((await input()).ok, true)
  await f.w.request('fixture.act', { do: 'stale_lease' })
  const stale = await input()
  assert.equal(!stale.ok && stale.error.code, 'stale_lease')
  assert.equal((await input()).ok, true)
})
