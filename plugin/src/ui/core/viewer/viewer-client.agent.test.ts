// What the agent does keeps the sidebar's picture at its full rate, as the person's input does.

import { assert, test } from 'orca/testing'
import type { Lease, Snapshot } from '../../../protocol.ts'
import { agentLease, snapshot, space } from '../../testing/snapshots.ts'
import { rig, type Rig } from '../../testing/viewer-rig.ts'

/** The agent's lease, with its newest action at `at`. */
const acted = (at: number): Lease => ({ owner: 'agent', epoch: 1, agent: { label: 'Claude', lastActionAt: at } })

const two = (rev: number, app: Lease, web: Lease = agentLease()): Snapshot =>
  snapshot(rev, { spaces: [space('app', { lease: app }), space('web', { lease: web })] })

const profiles = (r: Rig) => r.sent('viewer.setProfile').map((input) => input.profile)

test('the five minutes run from the agent\'s last action, as from the person\'s last input', async () => {
  const r = rig()
  await r.see(two(1, acted(100)))
  await r.open()
  await r.stills(240_000)
  await r.see(two(2, acted(200))) // at 4 min
  await r.stills(62_000)
  assert.deepEqual(profiles(r), [], 'still at full rate 5 minutes after it was opened')
  await r.stills(236_000)
  assert.deepEqual(profiles(r), [])
  await r.stills(4000) // 5 minutes after that action
  assert.deepEqual(profiles(r), ['idle'])
})

test('an unchanged lastActionAt does not keep it awake, and a newer one wakes it', async () => {
  const r = rig()
  await r.see(two(1, acted(100)))
  await r.open()
  for (let rev = 2; rev < 62; rev++) {
    await r.stills(6000)
    await r.see(two(rev, acted(100)))
  }
  assert.deepEqual(profiles(r), ['idle'])
  await r.see(two(100, acted(200)))
  assert.deepEqual(profiles(r), ['idle', 'panel'])
})

test('a first action of an agent that had none is use', async () => {
  const r = rig()
  await r.see(two(1, agentLease()))
  await r.open()
  await r.stills(302_000)
  await r.see(two(2, acted(100)))
  assert.deepEqual(profiles(r), ['idle', 'panel'])
})

test('another computer\'s agent does not count', async () => {
  const r = rig()
  await r.see(two(1, acted(100), acted(100)))
  await r.open()
  for (let rev = 2; rev < 62; rev++) {
    await r.stills(6000)
    await r.see(two(rev, acted(100), acted(rev * 1000)))
  }
  assert.deepEqual(profiles(r), ['idle'])
})

test('taking up another computer compares with that computer\'s own last action', async () => {
  const r = rig()
  await r.see(two(1, acted(100), acted(900)))
  await r.open('app')
  await r.open('web')
  await r.stills(240_000)
  await r.see(two(2, acted(100), acted(900))) // the same action, long past
  await r.stills(64_000)
  assert.deepEqual(profiles(r), ['idle'])
})

test('hidden stays idle, whatever the agent does', async () => {
  const r = rig()
  await r.see(two(1, acted(100)))
  await r.open()
  await r.picture(1)
  r.client.setVisible(false)
  await r.clock.advance(2000)
  await r.see(two(2, acted(200)))
  r.client.activity()
  await r.clock.advance(4000)
  assert.deepEqual(profiles(r), ['idle'])
})
