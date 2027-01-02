// Taking control and handing it back, what is said when either fails, and the external viewer's note.

import { assert, test } from 'orca/testing'
import { done, fail } from '../../core/result.ts'
import { settle } from '../../testing/fake-clock.ts'
import { after, keyPress, rig } from '../../testing/surface-rig.ts'
import { agentLease, askingLease, humanLease } from '../../testing/snapshots.ts'

test('take control waits for the answer, then holds it, focuses the canvas and takes input', async () => {
  const r = rig()
  await settle()
  await r.picture()
  let answer!: (value: unknown) => void
  r.answers['lease.take'] = () => new Promise((resolve) => (answer = resolve))
  const taking = r.surface.takeControl()
  await settle()
  assert.equal(r.surface.busy, 'taking')
  assert.equal(r.surface.space!.lease.owner, 'agent', 'nothing is assumed')
  assert.equal(r.surface.controlling, false)
  assert.equal(r.focused(), 0)
  answer(done({ lease: humanLease(2) }))
  assert.equal((await taking).ok, true)
  await settle()
  assert.equal(r.surface.busy, null)
  assert.equal(r.focused(), 1)
})

test('a focus moved to a field while take control is awaited stays there, and control is still given', async () => {
  const r = rig()
  await settle()
  await r.picture()
  const answer = late(r, 'lease.take')
  const taking = r.surface.takeControl()
  await settle()
  r.document.activeElement = {} // a name field, which the person is now typing in
  r.change('app', { lease: humanLease(2) })
  answer(done({ lease: humanLease(2) }))
  await taking
  await settle()
  await r.clock.advance(1000)
  assert.equal(r.focused(), 0)
  assert.equal(r.surface.space!.lease.owner, 'human')
  assert.equal(r.surface.controlling, true)
  assert.deepEqual(r.typed(), [])
})

test('a lease answer counts before any Snapshot says so, and a later Snapshot wins', async () => {
  const r = rig()
  await settle()
  await r.picture()
  r.answers['lease.take'] = () => done({ lease: humanLease(2) }) // the worker's Snapshot lags behind
  r.answers['state.get'] = () => Promise.reject(new Error('gone'))
  await r.surface.takeControl()
  await settle()
  assert.equal(r.surface.space!.lease.owner, 'human')
  r.change('app', { lease: agentLease(3) })
  r.post()
  assert.equal(r.surface.space!.lease.owner, 'agent')
})

test('hand back sends the releases before lease.handBack, with the note and the epoch', async () => {
  const r = rig()
  await r.control()
  r.surface.keyDown(keyPress('ShiftLeft'))
  r.surface.pointer({ kind: 'button', button: 'left', down: true, x: 0.5, y: 0.5, mods: [] })
  await r.clock.advance(500)
  r.surface.externalOpened = true
  const back = r.surface.handBack('signed in')
  assert.equal(r.surface.controlling, false, 'no more input')
  r.surface.keyDown(keyPress('KeyZ'))
  assert.equal((await back).ok, true)
  await settle()
  assert.deepEqual(r.typed(), ['ShiftLeft+', 'button@2', 'button@2', 'ShiftLeft-'])
  const names = r.calls.map((call) => call.name)
  assert.ok(names.lastIndexOf('viewer.input') < names.indexOf('lease.handBack'))
  assert.deepEqual(r.sent('lease.handBack'), [{ spaceId: 'app', epoch: 2, note: 'signed in', pageKey: null }])
  assert.equal(r.surface.space!.lease.owner, 'agent')
  assert.equal(r.surface.externalOpened, false)
})

test('hand back goes ahead when the releases do not drain in time', async () => {
  const r = rig()
  await r.control()
  r.answers['viewer.input'] = () => new Promise(() => {})
  r.surface.keyDown(keyPress('ShiftLeft'))
  const back = r.surface.handBack('')
  await r.clock.advance(2000)
  assert.equal((await back).ok, true)
  assert.equal(r.sent('lease.handBack').length, 1)
})

test('a failed hand back answers why, and can be tried again', async () => {
  const r = rig()
  await r.control()
  r.answers['lease.handBack'] = () => fail('backend_failed', 'The computer did not answer.')
  const first = await r.surface.handBack('note')
  assert.deepEqual(first, fail('backend_failed', 'The computer did not answer.'))
  assert.equal(r.surface.leaseError, 'The computer did not answer.')
  assert.equal(r.surface.busy, null)
  assert.equal(r.surface.space!.lease.owner, 'human')
  r.answers['lease.handBack'] = () => Promise.reject(new Error('timeout'))
  const second = await r.surface.handBack('note')
  assert.equal(!second.ok && second.error.code, 'backend_failed')
})

test('the external viewer note stays while control comes to the person, and goes when it leaves them', async () => {
  const r = rig()
  await settle()
  await r.picture()
  r.surface.externalOpened = true // opened to watch, before taking control
  r.change('app', { lease: askingLease(2) })
  r.post()
  await r.surface.takeControl()
  await settle()
  assert.equal(r.surface.space!.lease.owner, 'human')
  assert.equal(r.surface.externalOpened, true, 'hand back will close it, so the note box says so')
  r.change('app', { lease: agentLease(4) })
  r.post()
  assert.equal(r.surface.externalOpened, false)

  // A Snapshot that skips the time someone else had it still says control left the person.
  await r.surface.takeControl()
  await settle()
  r.surface.externalOpened = true
  r.change('app', { lease: humanLease(7) })
  r.post()
  assert.equal(r.surface.externalOpened, false)

  r.surface.externalOpened = true
  r.surface.show('web')
  assert.equal(r.surface.externalOpened, false, 'another Space')
})

test('why a lease change failed is kept for the strip until the next try; a stale lease says nothing', async () => {
  const r = rig()
  await settle()
  r.answers['lease.take'] = () => fail('backend_failed', 'The computer did not answer.')
  await r.surface.takeControl()
  assert.equal(r.surface.leaseError, 'The computer did not answer.')
  r.answers['lease.take'] = () => fail('stale_lease', 'moved on')
  const taking = r.surface.takeControl()
  assert.equal(r.surface.leaseError, null, 'cleared by the next try')
  await taking
  assert.equal(r.surface.leaseError, null)
})

test('why a take or hand back failed is not shown on another Space', async () => {
  const r = rig()
  await settle()
  await r.picture()
  r.answers['lease.take'] = () => after(r, 500, () => fail('backend_failed', 'The computer did not answer.'))
  const taking = r.surface.takeControl()
  r.surface.show('web')
  await r.clock.advance(500)
  await taking
  assert.equal(r.surface.space!.id, 'web')
  assert.equal(r.surface.leaseError, null)
})

test('the external viewer note goes when a request is handed back without taking control', async () => {
  const r = rig()
  await settle()
  r.change('app', { lease: askingLease(2) })
  r.post()
  r.surface.externalOpened = true // opened to look at what is asked
  await r.surface.handBack('')
  await settle()
  assert.equal(r.surface.space!.lease.owner, 'agent')
  assert.equal(r.surface.externalOpened, false)
})

test('the external viewer note goes when the shown Space changes, whoever holds it', async () => {
  const r = rig()
  await settle()
  r.surface.externalOpened = true
  r.surface.show('web')
  assert.equal(r.surface.externalOpened, false)
})

/** What a lease request is answered with only when the test says so. */
function late(r: ReturnType<typeof rig>, name: 'lease.take' | 'lease.handBack') {
  let answer!: (value: unknown) => void
  r.answers[name] = () => new Promise((resolve) => (answer = resolve))
  return (value: unknown) => answer(value)
}

test('Take Control answered after the surface closed asks for nothing more, and focuses nothing', async () => {
  const answers = [
    done({ lease: humanLease(2) }),
    done({ lease: humanLease(2), startError: { code: 'backend_failed', message: 'It did not start.' } }),
    fail('backend_failed', 'The computer did not answer.')
  ]
  for (const value of answers) {
    const r = rig()
    await settle()
    await r.picture()
    const answer = late(r, 'lease.take')
    const taking = r.surface.takeControl()
    await settle()
    r.surface.dispose()
    const asked = r.calls.length
    answer(value)
    await taking
    await settle()
    assert.equal(r.calls.length, asked)
    assert.equal(r.focused(), 0)
  }
})

test('a hand back answered after the surface closed asks for nothing more', async () => {
  const r = rig()
  await r.control()
  const answer = late(r, 'lease.handBack')
  const back = r.surface.handBack('')
  await settle()
  r.surface.dispose()
  const asked = r.calls.length
  answer(done({ lease: agentLease(3) }))
  await back
  await settle()
  assert.equal(r.calls.length, asked)
})

test('nothing is left listening for the focus after Take Control is refused, or answered to a closed surface', async () => {
  for (const value of [fail('backend_failed', 'The computer did not answer.'), done({ lease: humanLease(2) })]) {
    const r = rig()
    await settle()
    const answer = late(r, 'lease.take')
    const taking = r.surface.takeControl()
    await settle()
    assert.equal(r.listeners.get('focusin')?.size, 1)
    if (value.ok) r.surface.dispose()
    answer(value)
    await taking
    assert.equal(r.listeners.get('focusin')?.size, 0)
  }
})
