import { afterEach, assert, test } from 'orca/testing'
import { createFakeDaemon } from './testing/fake-daemon.ts'
import { startWorker, stopRig, until, waitHealth, type Rig } from './testing/rig.ts'
import { askingLease, daemonSnapshot, daemonSpace, humanLease } from './testing/wire.ts'

let rig: Rig | null = null
afterEach(async () => {
  await stopRig(rig)
  rig = null
})

const callsOf = (r: Rig, method: string) =>
  r.host.calls.filter((call) => call.method === method).map((call) => call.params)

test('a request for a person notifies once per epoch without the reason, and moves the status bar', async () => {
  const daemon = await createFakeDaemon({
    snapshot: daemonSnapshot({ spaces: [daemonSpace('app', { name: 'App', lease: askingLease() })] })
  })
  const r = await startWorker({ daemon })
  rig = r
  await waitHealth(r)
  await until(() => callsOf(r, 'notifications.show').length, (count) => count >= 1)
  assert.deepEqual(callsOf(r, 'notifications.show'), [
    { title: 'Pasokon', body: 'An agent needs you on App.' }
  ])
  assert.deepEqual(callsOf(r, 'statusBar.update'), [
    { id: 'pasokon', text: 'Pasokon: needs you', tone: 'warning' }
  ])

  daemon.update({
    spaces: [
      daemonSpace('app', {
        name: 'Renamed',
        lease: askingLease({ epoch: 2, reason: 'Different reason' })
      })
    ]
  })
  await until(
    () => r.worker.request('state.get'),
    (snapshot) => snapshot.spaces[0]?.name === 'Renamed'
  )
  assert.equal(callsOf(r, 'notifications.show').length, 1, 'same epoch, no second notification')
  assert.equal(callsOf(r, 'statusBar.update').length, 1)

  daemon.update({
    spaces: [daemonSpace('app', { name: 'Renamed', lease: humanLease({ epoch: 3 }) })]
  })
  await until(
    () => r.worker.request('state.get'),
    (snapshot) => snapshot.spaces[0]?.lease.owner === 'human'
  )
  assert.deepEqual(callsOf(r, 'statusBar.update').at(-1), {
    id: 'pasokon',
    text: 'Pasokon',
    tone: 'neutral'
  })
  assert.equal(callsOf(r, 'notifications.show').length, 1)

  daemon.update({
    spaces: [
      daemonSpace('app', {
        name: 'Renamed',
        lease: askingLease({ epoch: 4, reason: 'Again' })
      })
    ]
  })
  await until(() => callsOf(r, 'notifications.show').length, (count) => count >= 2)
  assert.deepEqual(callsOf(r, 'notifications.show').at(-1), {
    title: 'Pasokon',
    body: 'An agent needs you on Renamed.'
  })
  assert.deepEqual(callsOf(r, 'statusBar.update').at(-1), {
    id: 'pasokon',
    text: 'Pasokon: needs you',
    tone: 'warning'
  })
})

test('two Spaces needing a person notify each, and the bar goes back when none wait', async () => {
  const daemon = await createFakeDaemon({
    snapshot: daemonSnapshot({
      spaces: [
        daemonSpace('one', { name: 'One', lease: askingLease({ epoch: 2 }) }),
        daemonSpace('two', { name: 'Two', lease: askingLease({ epoch: 2 }) })
      ]
    })
  })
  const r = await startWorker({ daemon })
  rig = r
  await waitHealth(r)
  await until(() => callsOf(r, 'notifications.show').length, (count) => count >= 2)
  assert.equal(callsOf(r, 'notifications.show').length, 2)
  assert.equal(callsOf(r, 'statusBar.update').length, 1)

  daemon.update({ spaces: [] })
  await until(
    () => r.worker.request('state.get'),
    (snapshot) => snapshot.spaces.length === 0
  )
  assert.deepEqual(callsOf(r, 'statusBar.update').at(-1), {
    id: 'pasokon',
    text: 'Pasokon',
    tone: 'neutral'
  })
})
