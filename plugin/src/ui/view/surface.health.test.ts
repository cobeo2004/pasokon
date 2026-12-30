// What reaches the Space when pasokon stops being ready while the person is in control, and once it
// is ready again.

import { assert, test } from 'orca/testing'
import type { InputEvent } from '../../protocol.ts'
import { sendKeysFor } from '../core/input/send-keys.ts'
import { selectSpace } from '../core/state/store.ts'
import { fakeClock, settle } from '../testing/fake-clock.ts'
import { fakeHost } from '../testing/fake-host.ts'
import { createSurface } from './surface.ts'

const key = (name: string, code: string) => ({
  key: name,
  code,
  repeat: false,
  shiftKey: false,
  ctrlKey: false,
  altKey: false,
  metaKey: false
})
const shift = { ...key('Shift', 'ShiftLeft'), shiftKey: true }
const a = key('a', 'KeyA')
const c = { ...key('C', 'KeyC'), shiftKey: true }
const at = { x: 0.5, y: 0.5, mods: [] }
const button = (down: boolean): InputEvent => ({ kind: 'button', button: 'left', down, ...at })

/** A surface with a live picture and the person in control. */
async function rig() {
  const clock = fakeClock(1000)
  const odds = { handBackFails: false }
  // The one draw of three the worker makes is whether a hand back fails.
  const host = fakeHost(clock, (below) => (below === 3 && odds.handBackFails ? 0 : below - 1))
  const sent: string[] = []
  let takes = 0
  host.listen((name, input) => {
    if (name === 'lease.take') takes++
    if (name !== 'viewer.input') return
    for (const event of input.events as InputEvent[]) {
      sent.push(event.kind === 'key' ? `${event.code}${event.down ? '+' : '-'}` : event.kind === 'button' ? `${event.button}${event.down ? '+' : '-'}` : event.kind)
    }
  })
  const surface = createSurface({
    kind: 'panel',
    orca: host.orca as never,
    document: host.document as never,
    choose: selectSpace
  })
  await settle()
  await host.wait(100)
  void surface.takeControl()
  await host.wait(3000)
  assert.ok(surface.controlling, 'the rig has control')
  return { host, surface, sent, odds, takes: () => takes }
}

const SAID = 'Something went wrong with this computer.'
/** Whatever is sent once pasokon is not ready may only let go. */
const releasesOnly = (sent: string[]) => assert.deepEqual(sent.filter((event) => !event.endsWith('-')), [])

/** Text typed while the worker refuses input as too fast, so that it waits in the queue. */
async function typedAndWaiting(it: Awaited<ReturnType<typeof rig>>) {
  it.host.rateLimit(2000)
  for (const next of [a, key('b', 'KeyB')]) {
    it.surface.keyDown(next)
    it.surface.keyUp(next)
  }
  await it.host.wait(300)
  it.sent.length = 0
}

/** Shift, C and the left button held, all of them arrived. */
async function holding(it: Awaited<ReturnType<typeof rig>>) {
  it.surface.keyDown(shift)
  it.surface.keyDown(c)
  it.surface.pointer(button(true))
  await it.host.wait(1000)
  assert.deepEqual([...it.host.onSpace], ['ShiftLeft', 'KeyC', 'left'])
  it.sent.length = 0
}

/** Everything a person can do to send input. */
function tries(it: Awaited<ReturnType<typeof rig>>) {
  it.surface.keyDown(a)
  it.surface.keyUp(a)
  it.surface.keyUp(shift)
  it.surface.pointer({ kind: 'move', ...at })
  it.surface.pointer(button(true))
  it.surface.pointer({ kind: 'scroll', dx: 0, dy: 40, ...at })
  return it.surface.sendKeys(sendKeysFor('linux')[0]!.events)
}

for (const state of ['blocked', 'checking'] as const) {
  test(`health "${state}": what is held is let go, then nothing more goes`, async () => {
    const it = await rig()
    await holding(it)
    it.host.setHealth(state)
    await it.host.wait(1000)
    assert.deepEqual(it.sent, ['left-', 'KeyC-', 'ShiftLeft-'])
    assert.deepEqual([...it.host.onSpace], [])
    assert.equal(it.surface.controlling, false)
    assert.equal(it.surface.ready, false)
    it.sent.length = 0
    assert.equal(tries(it), false)
    it.surface.releaseAll()
    await it.host.wait(5000)
    assert.deepEqual(it.sent, [])
  })
}

test('ready again, input goes on without control being taken again', async () => {
  const it = await rig()
  await holding(it)
  it.host.setHealth('blocked')
  await it.host.wait(1000)
  it.host.setHealth('ok')
  await it.host.wait(1000)
  assert.equal(it.surface.ready, true)
  assert.equal(it.surface.controlling, true)
  it.sent.length = 0
  it.surface.keyDown(a)
  it.surface.keyUp(a)
  await it.host.wait(1000)
  assert.deepEqual(it.sent, ['KeyA+', 'KeyA-'])
  assert.equal(it.takes(), 1)
})

test('Hand Back works while pasokon is not ready', async () => {
  const it = await rig()
  await holding(it)
  it.host.setHealth('blocked')
  await it.host.wait(1000)
  const back = it.surface.handBack('')
  await it.host.wait(5000)
  assert.equal((await back).ok, true)
  assert.equal(it.host.app.lease.owner, 'agent')
})

test('releases that fail are sent again, though pasokon is still not ready', async () => {
  const it = await rig()
  await holding(it)
  it.host.failInput(1500)
  it.host.setHealth('blocked')
  await it.host.wait(1000)
  for (let i = 0; i < 6; i++) await it.host.wait(1000)
  assert.deepEqual([...it.host.onSpace], [])
})

test('typing that waits is dropped when pasokon stops being ready, and is said to be lost', async () => {
  const it = await rig()
  await typedAndWaiting(it)
  it.host.setHealth('blocked')
  for (let i = 0; i < 8; i++) await it.host.wait(1000)
  releasesOnly(it.sent)
  assert.deepEqual([...it.host.onSpace], [])
  assert.equal(it.surface.inputError, SAID)
})

test('the answer to what left before the loss does not take the message away', async () => {
  const it = await rig()
  for (const next of [a, key('b', 'KeyB')]) {
    it.surface.keyDown(next)
    it.surface.keyUp(next)
  }
  it.host.setHealth('blocked') // the first press has left, and is not answered yet
  await it.host.wait(3000)
  assert.equal(it.surface.inputError, SAID)
})

test('nothing is said when only the pointer was waiting', async () => {
  const it = await rig()
  await holding(it)
  it.surface.pointer({ kind: 'move', ...at })
  it.surface.pointer({ kind: 'move', ...at, x: 0.6 })
  it.host.setHealth('blocked')
  await it.host.wait(3000)
  assert.equal(it.surface.inputError, null)
})

for (const fails of [false, true]) {
  test(`pasokon stops being ready while a hand back ${fails ? 'that fails ' : ''}is draining: what waits never goes`, async () => {
    const it = await rig()
    it.surface.keyDown(shift)
    await it.host.wait(1000)
    await typedAndWaiting(it)
    it.odds.handBackFails = fails
    const back = it.surface.handBack('')
    it.host.setHealth('blocked')
    for (let i = 0; i < 8; i++) await it.host.wait(1000)
    releasesOnly(it.sent)
    assert.equal((await back).ok, !fails)
    assert.equal(it.host.app.lease.owner, fails ? 'human' : 'agent')
    assert.deepEqual([...it.host.onSpace], [])
    if (fails) assert.equal(it.surface.inputError, SAID)
  })
}

test('releases that ran out of tries go once pasokon is ready again', async () => {
  const it = await rig()
  await holding(it)
  it.host.failInput(15_000)
  it.host.setHealth('blocked')
  for (let i = 0; i < 20; i++) await it.host.wait(1000)
  assert.ok(it.host.onSpace.size, 'the rig has given up on them')
  it.host.setHealth('ok')
  await it.host.wait(3000)
  assert.deepEqual([...it.host.onSpace], [])
})
