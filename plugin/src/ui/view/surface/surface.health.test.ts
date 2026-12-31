// What reaches the Space when pasokon stops being ready while the person is in control, and once it
// is ready again.

import { assert, test } from 'orca/testing'
import { sendKeysFor } from '../../core/input/send-keys.ts'
import { humanLease } from '../../testing/snapshots.ts'
import { a, at, button, c, holding, key, rig, SAID, shift } from '../../testing/control-rig.ts'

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

/** Shift, C and the button stay down on the Space: their releases ran out of tries while not ready. */
async function givenUp(it: Awaited<ReturnType<typeof rig>>) {
  await holding(it)
  it.host.failInput(15_000)
  it.host.setHealth('blocked')
  for (let i = 0; i < 20; i++) await it.host.wait(1000)
  assert.ok(it.host.onSpace.size, 'the rig has given up on them')
  it.sent.length = 0
}

test('ready again, a held key whose first release then fails is still let go', async () => {
  const it = await rig()
  await givenUp(it)
  it.host.failInput(1500)
  it.host.setHealth('ok')
  for (let i = 0; i < 8; i++) await it.host.wait(1000)
  assert.deepEqual([...it.host.onSpace], [])
})

test('what is typed the moment pasokon is ready again arrives, after what was owed', async () => {
  const it = await rig()
  await givenUp(it)
  it.host.setHealth('ok')
  it.surface.keyDown(a)
  it.surface.keyUp(a)
  await it.host.wait(3000)
  assert.deepEqual(it.sent, ['left-', 'KeyC-', 'ShiftLeft-', 'KeyA+', 'KeyA-'])
  assert.equal(it.surface.inputError, null)
})

test('a Command held as pasokon stops being ready does not join the next key', async () => {
  const it = await rig()
  const command = (side: 'Left' | 'Right') => ({ ...key('Meta', `Meta${side}`), metaKey: true })
  it.surface.keyDown(command('Left'))
  await it.host.wait(1000)
  it.host.setHealth('blocked')
  await it.host.wait(1000)
  it.surface.keyUp(command('Left')) // let go while no key is taken
  it.host.setHealth('ok')
  await it.host.wait(1000)
  it.sent.length = 0
  it.surface.keyDown(command('Right'))
  it.surface.keyUp(command('Right'))
  await it.host.wait(1000)
  // Were the left one still remembered, this would go as the right Control.
  assert.deepEqual(it.sent, ['MetaRight+', 'MetaRight-'])
})

/** Shift, C and the button held; C is let go and that is refused, naming a wait of 1499 ms. */
async function releaseRefused(it: Awaited<ReturnType<typeof rig>>) {
  await holding(it)
  it.host.rateLimit(100)
  it.surface.keyUp(c)
  await it.host.wait(100)
  assert.deepEqual(it.sent, ['KeyC-'])
  it.sent.length = 0
}

test('a release refused for the rate limit goes once the wait ends, through not ready and ready again', async () => {
  const it = await rig()
  await releaseRefused(it)
  it.host.setHealth('blocked')
  await it.host.wait(300)
  it.host.setHealth('ok')
  await it.host.wait(900)
  assert.deepEqual(it.sent, [], 'nothing before the wait ends')
  await it.host.wait(1000)
  assert.equal(it.sent.filter((event) => event === 'KeyC-').length, 1)
  assert.deepEqual([...it.host.onSpace], [])
})

test('the wait holds across a new lease too', async () => {
  const it = await rig()
  await releaseRefused(it)
  it.host.change({ lease: humanLease(it.host.app.lease.epoch + 1) })
  it.surface.keyDown(a)
  it.surface.keyUp(a)
  await it.host.wait(1200)
  assert.deepEqual(it.sent, [], 'nothing before the wait ends')
  await it.host.wait(1000)
  assert.deepEqual(it.sent, ['KeyA+', 'KeyA-'])
  assert.deepEqual([...it.host.onSpace], [])
})

test('held keys are let go at once, while the page is still drawn as it was', async () => {
  const it = await rig()
  await holding(it)
  it.host.setHealth('blocked')
  await it.host.wait(100)
  assert.equal(it.surface.settling, true)
  assert.equal(it.surface.ready, false)
  assert.deepEqual(it.sent, ['left-', 'KeyC-', 'ShiftLeft-'])
})
