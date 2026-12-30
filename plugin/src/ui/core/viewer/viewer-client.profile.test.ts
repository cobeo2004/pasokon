import { assert, test } from 'orca/testing'
import type { Result } from '../../../protocol.ts'
import { settle } from '../../testing/fake-clock.ts'
import { agentLease, humanLease } from '../../testing/snapshots.ts'
import { deferred, rig, shown } from '../../testing/viewer-rig.ts'
import { done, fail } from '../result.ts'

test('hidden for 2 s uses the idle profile, and visible restores it', async () => {
  const r = rig({ surface: 'tab' })
  await r.open()
  await r.picture(1)
  r.client.setVisible(false)
  await r.clock.advance(1999)
  r.client.setVisible(true)
  await r.clock.advance(5000)
  assert.deepEqual(r.sent('viewer.setProfile'), [], 'a short look away changes nothing')
  r.client.setVisible(false)
  await r.clock.advance(1999)
  assert.deepEqual(r.sent('viewer.setProfile'), [])
  await r.clock.advance(1)
  assert.deepEqual(r.sent('viewer.setProfile'), [{ viewerId: 'v1', profile: 'idle' }])
  r.client.setVisible(true)
  await settle()
  assert.deepEqual(r.sent('viewer.setProfile').at(-1), { viewerId: 'v1', profile: 'tab' })
})

test('a viewer opened while long hidden starts idle', async () => {
  const r = rig()
  r.client.setVisible(false)
  await r.clock.advance(2000)
  await r.open()
  assert.equal(r.sent('viewer.open')[0].profile, 'idle')
})

test('a panel left alone for 5 minutes goes idle until it is used', async () => {
  const r = rig()
  await r.open()
  await r.stills(298_000)
  assert.deepEqual(r.sent('viewer.setProfile'), [])
  await r.stills(4000)
  assert.deepEqual(r.sent('viewer.setProfile'), [{ viewerId: 'v1', profile: 'idle' }])
  r.client.activity()
  await settle()
  assert.deepEqual(r.sent('viewer.setProfile').at(-1), { viewerId: 'v1', profile: 'panel' })
})

test('a lease change wakes an idle panel', async () => {
  const r = rig()
  await r.see(shown(1))
  await r.open()
  await r.stills(302_000)
  await r.see(shown(2))
  assert.equal(r.sent('viewer.setProfile').length, 1, 'the same lease is no change')
  await r.see(shown(3, 'running', 'ok', agentLease(2)))
  assert.deepEqual(r.sent('viewer.setProfile').at(-1), { viewerId: 'v1', profile: 'panel' })
})

test('a panel never goes idle while the person controls the Space, and the tab never', async () => {
  const panel = rig()
  await panel.see(shown(1, 'running', 'ok', humanLease()))
  await panel.open()
  await panel.stills(600_000)
  assert.deepEqual(panel.sent('viewer.setProfile'), [])

  const tab = rig({ surface: 'tab' })
  await tab.open()
  await tab.stills(600_000)
  assert.deepEqual(tab.sent('viewer.setProfile'), [])
})

test('a refused profile change is sent again with the next heartbeat', async () => {
  const r = rig()
  await r.open()
  await r.picture(1)
  r.answers['viewer.setProfile'] = () => Promise.reject(new Error('no'))
  r.client.setVisible(false)
  await r.clock.advance(2000)
  const tries = r.sent('viewer.setProfile').length
  r.answers['viewer.setProfile'] = () => done(null)
  await r.clock.advance(4000)
  assert.equal(r.sent('viewer.setProfile').length, tries + 1)
})

test('a refused profile change waits 2 s before it is asked again, however often the pointer moves', async () => {
  for (const refusal of [() => fail('backend_failed', 'no'), () => Promise.reject(new Error('no'))]) {
    const r = rig()
    await r.open()
    await r.stills(302_000)
    const before = r.sent('viewer.setProfile').length
    r.answers['viewer.setProfile'] = refusal
    for (let i = 0; i < 120; i++) {
      r.client.activity() // 1.9 s of pointer movement
      await r.clock.advance(16)
    }
    assert.equal(r.sent('viewer.setProfile').length, before + 1)
    await r.clock.advance(100)
    r.client.activity()
    await settle()
    assert.equal(r.sent('viewer.setProfile').length, before + 2)
  }
})

test('a refused profile change goes back to the last profile the worker accepted', async () => {
  const r = rig({ surface: 'tab' })
  await r.open()
  await r.picture(1)
  const waiting: ReturnType<typeof deferred<Result>>[] = []
  r.answers['viewer.setProfile'] = () => {
    waiting.push(deferred<Result>())
    return waiting.at(-1)!.promise
  }
  r.client.setVisible(false)
  await r.clock.advance(2000) // asks for idle
  r.client.setVisible(true) // asks for tab again before that is answered
  await settle()
  for (const answer of waiting) answer.resolve(fail('backend_failed', 'no'))
  await settle()
  await r.clock.advance(6000)
  assert.deepEqual(
    r.sent('viewer.setProfile').map((input) => input.profile),
    ['idle', 'tab'],
    'the worker still has the tab profile, so there is nothing more to ask'
  )
})

test('a slow accepted idle after a refused tab does not leave a visible tab on stills', async () => {
  for (const late of [0, 3000]) {
    const r = rig({ surface: 'tab' })
    await r.open()
    await r.picture(1)
    const idle = deferred<Result>()
    r.answers['viewer.setProfile'] = ({ profile }) => (profile === 'idle' ? idle.promise : fail('backend_failed', 'no'))
    r.client.setVisible(false)
    await r.clock.advance(2000)
    r.client.setVisible(true) // asks for the tab profile again, and is refused
    await r.clock.advance(late)
    r.answers['viewer.setProfile'] = () => done(null)
    idle.resolve(done(null)) // the worker is on idle after all
    await r.clock.advance(4000)
    assert.deepEqual(r.sent('viewer.setProfile').map((input) => input.profile), ['idle', 'tab', 'tab'], `${late} ms later`)
  }
})

test('a lost answer to a profile change does not leave a visible tab on stills', async () => {
  const r = rig({ surface: 'tab' })
  await r.open()
  await r.picture(1)
  let worker = 'tab'
  r.answers['viewer.setProfile'] = ({ profile }) => {
    worker = profile
    // The worker does both, but its answer to the first never gets back.
    if (profile === 'idle') throw Object.assign(new Error('lost'), { code: 'timeout' })
    return done(null)
  }
  r.client.setVisible(false)
  await r.clock.advance(2000) // asks for idle
  r.client.setVisible(true) // shown again before a refused change may be asked again
  await r.clock.advance(4000)
  assert.equal(worker, 'tab')
})

test('profile changes answered out of order do not leave a visible tab on stills', async () => {
  const r = rig({ surface: 'tab' })
  await r.open()
  await r.picture(1)
  const waiting: ReturnType<typeof deferred<Result>>[] = []
  r.answers['viewer.setProfile'] = () => {
    waiting.push(deferred<Result>())
    return waiting.at(-1)!.promise
  }
  for (let turn = 0; turn < 2; turn++) {
    r.client.setVisible(false)
    await r.clock.advance(2000) // asks for idle
    r.client.setVisible(true) // and for tab again
    await settle()
  }
  r.answers['viewer.setProfile'] = () => done(null)
  // The worker takes the first tab, then the second idle, which it is left holding.
  for (const [i, ok] of [[1, true], [3, false], [2, true], [0, false]] as const) {
    waiting[i]!.resolve(ok ? done(null) : fail('backend_failed', 'no'))
    await settle()
  }
  await r.clock.advance(4000)
  assert.deepEqual(r.sent('viewer.setProfile').map((input) => input.profile), ['idle', 'tab', 'idle', 'tab', 'tab'])
})
