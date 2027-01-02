// A surface with the person in control, over the fake host, for tests of what reaches the Space.

import { assert } from 'orca/testing'
import type { InputEvent } from '../../protocol.ts'
import { selectSpace } from '../core/state/selection.ts'
import { createSurface } from '../view/surface/surface.ts'
import { fakeClock, settle } from './fake-clock.ts'
import { fakeHost } from './fake-host.ts'

export const key = (name: string, code: string) => ({
  key: name,
  code,
  repeat: false,
  shiftKey: false,
  ctrlKey: false,
  altKey: false,
  metaKey: false
})
export const shift = { ...key('Shift', 'ShiftLeft'), shiftKey: true }
export const a = key('a', 'KeyA')
export const c = { ...key('C', 'KeyC'), shiftKey: true }
export const at = { x: 0.5, y: 0.5, mods: [] }
export const button = (down: boolean): InputEvent => ({ kind: 'button', button: 'left', down, ...at })

/** A surface with a live picture and the person in control. */
export async function rig() {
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

/** What the surface says of input that did not arrive. */
export const SAID = 'Something went wrong with this computer.'

/** Shift, C and the left button held, all of them arrived. */
export async function holding(it: Awaited<ReturnType<typeof rig>>) {
  it.surface.keyDown(shift)
  it.surface.keyDown(c)
  it.surface.pointer(button(true))
  await it.host.wait(1000)
  assert.deepEqual([...it.host.onSpace], ['ShiftLeft', 'KeyC', 'left'])
  it.sent.length = 0
}
