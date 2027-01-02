// Chords sent from a menu: what arrives at the Space, and when nothing may.

import { assert, test } from 'orca/testing'
import type { InputEvent, Space } from '../../../protocol.ts'
import { sendKeysFor } from '../../core/input/send-keys.ts'
import { selectSpace } from '../../core/state/selection.ts'
import { fakeClock, settle } from '../../testing/fake-clock.ts'
import { fakeHost } from '../../testing/fake-host.ts'
import { createSurface } from './surface.ts'

const press = (key: string, code: string, shiftKey: boolean) => ({
  key,
  code,
  repeat: false,
  shiftKey,
  ctrlKey: false,
  altKey: false,
  metaKey: false
})

/** A surface with a live picture, the person in control unless `held` is false. */
async function rig({ guest = 'linux' as Space['guest'], held = true } = {}) {
  const clock = fakeClock(1000)
  // The largest answer each time: slow, and a hand back that is not refused.
  const host = fakeHost(clock, (below) => below - 1)
  const sent: InputEvent[] = []
  host.listen((name, input) => {
    if (name === 'viewer.input') sent.push(...input.events)
  })
  const surface = createSurface({
    kind: 'panel',
    orca: host.orca as never,
    document: host.document as never,
    choose: selectSpace
  })
  await settle()
  host.change({ guest })
  await host.wait(100)
  if (held) {
    void surface.takeControl()
    await host.wait(3000)
    assert.ok(surface.controlling, 'the rig has control')
  }
  return { host, surface, sent }
}

const keys = (events: InputEvent[]) =>
  events.map((event) => (event.kind === 'key' ? `${event.code}${event.down ? '+' : '-'}` : event.kind))

for (const guest of ['linux', 'windows', 'macos'] as const) {
  test(`every chord of a ${guest} computer arrives as it is, and leaves nothing held`, async () => {
    const { host, surface, sent } = await rig({ guest })
    for (const { label, events } of sendKeysFor(guest)) {
      sent.length = 0
      assert.equal(surface.sendKeys(events), true, label)
      await host.wait(1000)
      assert.deepEqual(sent, events, label)
      assert.deepEqual([...host.onSpace], [], label)
    }
  })
}

test('Super arrives as Meta and never as Control', async () => {
  const { host, surface, sent } = await rig()
  surface.sendKeys(sendKeysFor('linux').find((entry) => entry.label === 'Super')!.events)
  await host.wait(1000)
  assert.deepEqual(keys(sent), ['MetaLeft+', 'MetaLeft-'])
  assert.ok(sent.every((event) => event.kind === 'key' && event.key === 'Meta' && !event.mods.includes('control')))
})

test('a key still held is let go first, so it cannot join the chord', async () => {
  const { host, surface, sent } = await rig()
  surface.keyDown(press('Shift', 'ShiftLeft', true))
  await host.wait(1000)
  sent.length = 0
  surface.sendKeys(sendKeysFor('linux')[0]!.events)
  await host.wait(1000)
  assert.deepEqual(keys(sent), ['ShiftLeft-', 'ControlLeft+', 'KeyW+', 'KeyW-', 'ControlLeft-'])
  assert.deepEqual([...host.onSpace], [])
  sent.length = 0
  surface.keyUp(press('Shift', 'ShiftLeft', false)) // the finger comes off afterwards
  await host.wait(1000)
  assert.deepEqual(sent, [])
})

const ctrlW = sendKeysFor('linux')[0]!.events

test('without control nothing is sent', async () => {
  const { host, surface, sent } = await rig({ held: false })
  assert.equal(surface.sendKeys(ctrlW), false)
  await host.wait(1000)
  assert.deepEqual(sent, [])
})

test('during a hand back nothing is sent', async () => {
  const { host, surface, sent } = await rig()
  const back = surface.handBack('')
  assert.equal(surface.sendKeys(ctrlW), false)
  await host.wait(5000)
  assert.equal((await back).ok, true)
  assert.deepEqual(sent, [])
})

test('while contact is lost nothing is sent', async () => {
  const { host, surface, sent } = await rig()
  host.cutOff(60_000, 'timeout')
  for (let i = 0; i < 20 && !surface.store.lost; i++) await host.wait(1000)
  assert.ok(surface.store.lost)
  assert.equal(surface.sendKeys(ctrlW), false)
  await host.wait(1000)
  assert.deepEqual(sent, [])
})
