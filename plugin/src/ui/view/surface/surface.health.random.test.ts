// Random sessions in which pasokon stops being ready and is ready again while input fails and is
// refused as too fast. Each ends with releases failing, then pasokon ready and input working soon
// after: nothing may be left down, with no further key or click from the person.

import { assert, test } from 'orca/testing'
import type { InputEvent } from '../../../protocol.ts'
import { selectSpace } from '../../core/state/selection.ts'
import { fakeClock, settle } from '../../testing/fake-clock.ts'
import { fakeHost } from '../../testing/fake-host.ts'
import { random } from '../../testing/random.ts'
import { createSurface } from './surface.ts'

const SEEDS = 200
const STEPS = 30
const KEYS = ['KeyA', 'KeyB', 'KeyC', 'ShiftLeft']

const keyEvent = (code: string) => ({ key: code, code, repeat: false, shiftKey: false, ctrlKey: false, altKey: false, metaKey: false })
const button = (down: boolean): InputEvent => ({ kind: 'button', button: 'left', down, x: 0.5, y: 0.5, mods: [] })

async function session(seed: number) {
  const chance = random(seed)
  // The one draw of two the worker makes is whether a failed send got there all the same. Here it
  // seldom does, or most releases that fail would have let go anyway.
  const host = fakeHost(fakeClock(1000), (below) => (below === 2 && chance(8) ? 1 : chance(below)))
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

  let ready = true
  const turn = () => host.setHealth((ready = !ready) ? 'ok' : chance(2) ? 'blocked' : 'checking')
  const moves = [
    () => surface.keyDown(keyEvent(KEYS[chance(KEYS.length)]!)),
    () => surface.keyDown(keyEvent(KEYS[chance(KEYS.length)]!)),
    () => void surface.keyUp(keyEvent(KEYS[chance(KEYS.length)]!)),
    () => surface.pointer(button(chance(2) === 0)),
    () => surface.releaseAll(),
    () => host.failInput(chance(8000)),
    () => host.rateLimit(chance(1500)),
    turn,
    turn
  ]
  for (let step = 0; step < STEPS; step++) {
    moves[chance(moves.length)]!()
    await host.wait(chance(600))
  }

  // A key goes down, then pasokon stops being ready with input failing: long enough, often enough,
  // that the releases are given up.
  host.heal()
  if (!ready) turn()
  await host.wait(1000)
  surface.keyDown(keyEvent(KEYS[chance(KEYS.length)]!))
  await host.wait(3000)
  host.failInput(chance(12_000))
  turn()
  for (let i = 0; i < 12; i++) await host.wait(1000)
  const gaveUp = host.onSpace.size > 0
  // Ready, and input works within 3 s: the first releases sent may still fail.
  host.heal()
  host.failInput(chance(3000))
  turn()
  for (let i = 0; i < 12; i++) await host.wait(1000)
  const down = [...host.onSpace]
  surface.dispose()
  return { down, gaveUp }
}

test('seeded sessions: once pasokon is ready again and input works, no key is down', async () => {
  const bad: string[] = []
  let gaveUp = 0
  for (let seed = 1; seed <= SEEDS; seed++) {
    const result = await session(seed)
    if (result.down.length) bad.push(`seed ${seed}: ${result.down.join(' ')}`)
    if (result.gaveUp) gaveUp++
  }
  assert.deepEqual(bad, [])
  // Sessions in which nothing was owed at the return would prove little.
  assert.ok(gaveUp > SEEDS / 10, `releases given up before the return ${gaveUp}`)
})
