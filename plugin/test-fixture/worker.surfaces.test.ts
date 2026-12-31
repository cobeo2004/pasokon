import { afterEach, assert, test } from 'orca/testing'
import { stopWorker } from './worker/rig.ts'
import { surfaces, type Surfaces } from './worker/surfaces.ts'

afterEach(stopWorker)

/** Each ends the viewer there is, and pasokon or the computer is back 2 s later at most. */
const RESTARTS = {
  service: async ({ f, run, service }: Surfaces) => {
    const health = (like: 'not-ready' | 'checking' | 'agent-working') => f.w.request('fixture.act', { do: 'health', like })
    service(false)
    await health('not-ready')
    await f.w.request('fixture.act', { do: 'end', why: 'sidecar_lost' })
    await run(1000)
    service(true)
    await health('checking')
    await run(1000)
    await health('agent-working')
  },
  computer: async ({ f, run }: Surfaces) => {
    await f.w.request('space.run', { spaceId: 'app', op: 'stop' })
    await run(1000)
    await f.w.request('space.run', { spaceId: 'app', op: 'start' })
  }
}

test('a panel that timed out while hidden does not take the picture back from the tab; Show here does', async () => {
  const { run, panel, tab } = await surfaces()
  panel.client.open('app', true)
  await run(500)
  assert.equal(panel.shows(), 'live')
  panel.sleep(true)
  await run(10_000)
  assert.equal(panel.shows(), 'timed_out')
  tab.client.open('app', true)
  await run(500)
  panel.sleep(false)
  await run(5000)
  assert.deepEqual([panel.shows(), tab.shows()], ['displaced', 'live'])
  panel.client.open('app', true) // Show here
  await run(500)
  assert.deepEqual([panel.shows(), tab.shows()], ['live', 'displaced'])
})

test('a heartbeat answering gone before the displaced post does not take the picture back either', async () => {
  const { f, run, panel, tab } = await surfaces()
  panel.client.open('app', true)
  await run(500)
  tab.client.open('app', true)
  await f.clock.advance(2000) // the panel's heartbeat is answered before any post reaches it
  assert.equal(panel.shows(), 'displaced')
  await run(5000)
  assert.deepEqual([panel.shows(), tab.shows()], ['displaced', 'live'])
})

test('with nobody else live, a panel that timed out reopens by itself', async () => {
  const { run, panel } = await surfaces()
  panel.client.open('app', true)
  await run(500)
  panel.sleep(true)
  await run(10_000)
  assert.equal(panel.shows(), 'timed_out')
  panel.sleep(false)
  await run(1000)
  assert.equal(panel.shows(), 'live')
})

test('a lost close does not keep the panel from its own picture', async () => {
  const { run, mute, panel } = await surfaces()
  panel.client.open('app', true)
  await run(1000)
  mute(true) // no frame reaches it: silent for 10 s by 11 s in
  await run(9500)
  panel.limit('viewer.close', 'viewer.open')
  await run(1000)
  mute(false)
  await run(5000)
  assert.equal(panel.shows(), 'live')
  assert.deepEqual(panel.asked, [true, false, false])
})

test('a Show here held 5 s by a rate limit does not take the picture from the tab chosen meanwhile', async () => {
  const { run, panel, tab } = await surfaces()
  panel.client.open('app', true)
  await run(500)
  tab.client.open('app', true)
  await run(500)
  panel.limitFor(5000)
  panel.limit('viewer.open')
  panel.client.open('app', true) // Show here
  await run(1000)
  tab.client.open('app', true) // and back to the tab after all
  await run(6000)
  assert.deepEqual([panel.shows(), tab.shows()], ['displaced', 'live'])
  assert.deepEqual(panel.asked, [true, true, false])
})

test('the tab closes, and the panel has the picture back within 5 s and the open', async () => {
  const { run, see, panel, tab } = await surfaces()
  await see()
  panel.client.open('app', true)
  await run(500)
  tab.client.open('app', true)
  await run(20_000)
  assert.deepEqual([panel.shows(), tab.shows()], ['displaced', 'live'])
  tab.client.dispose()
  await run(5500)
  assert.equal(panel.shows(), 'live')
  assert.ok(panel.asked.slice(1).every((takeOver) => !takeOver))
})

test('both open for a minute, the picture never moves by itself', async () => {
  const { f, run, see, panel, tab } = await surfaces()
  await see()
  panel.client.open('app', true)
  await run(500)
  tab.client.open('app', true)
  await run(60_000)
  assert.deepEqual([panel.shows(), tab.shows()], ['displaced', 'live'])
  assert.ok(panel.asked.length > 10, `the panel asked ${panel.asked.length} times`)
  assert.deepEqual(tab.asked, [true])
  assert.equal(f.ended().length, 1, 'only the panel was ever displaced')
})

for (const [what, restart] of Object.entries(RESTARTS)) {
  test(`the tab has the picture again after the ${what} restarts, whatever moment of its 5 s the panel was in`, async () => {
    for (let into = 0; into < 5000; into += 500) {
      const both = await surfaces()
      const { run, see, panel, tab } = both
      await see(1500)
      panel.client.open('app', true)
      await run(500)
      tab.client.open('app', true)
      await run(500 + into)
      await restart(both)
      await run(12_000)
      assert.deepEqual([panel.shows(), tab.shows()], ['displaced', 'live'], `${into} ms into its wait`)
      panel.client.dispose()
      tab.client.dispose()
      await stopWorker()
    }
  })
}
