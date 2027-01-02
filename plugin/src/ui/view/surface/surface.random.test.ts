// Random sessions on a whole surface, with a fixed list of seeds. A person presses, holds, clicks,
// blurs and hands back on the canvas, over a worker that drops out, limits the rate, answers late and
// fails, while others move the lease and the Space goes busy. The tests beside this one fix the cases
// already found; this one looks for timings.

import { assert, test } from 'orca/testing'
import type { InputEvent } from '../../../protocol.ts'
import { selectSpace } from '../../core/state/selection.ts'
import { fakeClock, settle } from '../../testing/fake-clock.ts'
import { fakeHost } from '../../testing/fake-host.ts'
import { short } from '../../testing/fake-space.ts'
import { random } from '../../testing/random.ts'
import { agentLease, askingLease } from '../../testing/snapshots.ts'
import { createScreenInput } from '../screen/screen-input.ts'
import { canTake } from '../screen/screen-model.ts'
import { createSurface } from './surface.ts'

// 209 is the one that has contact come back while a hand back is unanswered, with releases owed.
const SEEDS = [...Array.from({ length: 80 }, (_, i) => i + 1), 209]
const STEPS = 60
const KEYS = ['KeyA', 'KeyB', 'ShiftLeft', 'Enter']
const ON_PICTURE = 400
const BESIDE = 50

const lets = (event: InputEvent) => (event.kind === 'key' || event.kind === 'button') && !event.down

/**
 * What went wrong in one session, and how much it did. With `health`, pasokon stops being ready and
 * is ready again at random too, more often while a hand back is draining.
 */
async function session(seed: number, { health = false } = {}) {
  const chance = random(seed)
  const clock = fakeClock(1000)
  const host = fakeHost(clock, chance)
  const { canvas, fire, wait } = host
  const wrong: string[] = []
  const counts = { inputs: 0, takes: 0, handBacks: 0, freed: 0, said: 0, drains: 0 }
  let ready = true
  /** True while an event that may take control is being handled. */
  let pressing = false

  host.listen((name, asked) => {
    if (name === 'lease.handBack') counts.handBacks++
    if (name === 'lease.take') {
      counts.takes++
      if (!pressing) wrong.push('lease.take came from no press')
    }
    if (name !== 'viewer.input') return
    counts.inputs++
    const why = host.handing
      ? 'after a hand back was asked for'
      : host.app.lease.owner !== 'human'
        ? 'without the lease'
        : host.app.status.kind !== 'running'
          ? 'to a Space that is not running'
          : surface.store.lost
            ? 'while contact was lost'
            : !ready && !asked.events.every(lets)
              ? 'that is not a release while pasokon was not ready'
              : null
    if (why) wrong.push(`input sent ${why}: ${asked.events.map(short).join(' ')}`)
    if (!ready) counts.freed++
  })

  const surface = createSurface({
    kind: 'panel',
    orca: host.orca as never,
    document: host.document as never,
    choose: selectSpace
  })
  const input = createScreenInput(surface, {
    taking: () => {
      const health = surface.store.snapshot?.health.state ?? null // as the screen has it
      return canTake({ space: surface.space, viewer: surface.viewer, lost: surface.store.lost, health, busy: surface.busy })
    },
    onPaste: () => {}
  })
  surface.onChange(() => {
    if (!surface.controlling) input.forget() // as the screen does
  })

  const keys = new Set<string>()
  /** The button held, and whether its press began on the picture while someone else had control. */
  let button: { real: boolean } | null = null
  const flags = () => ({ shiftKey: keys.has('ShiftLeft'), ctrlKey: false, altKey: false, metaKey: false, preventDefault() {} })
  const keyEvent = (code: string, repeat = false) => ({ ...flags(), code, key: code, repeat })
  const at = (y: number, buttons: number) => ({ ...flags(), clientX: 200 + chance(400), clientY: y, buttons, pointerId: 1 })
  const somewhere = () => (chance(3) === 0 ? BESIDE : ON_PICTURE)
  const held = () => [...keys][chance(keys.size)]!

  function keyDown(code: string): void {
    keys.add(code)
    pressing = true
    if (host.focused) fire('keydown', keyEvent(code))
    pressing = false
  }
  function keyUp(code: string): void {
    keys.delete(code)
    if (host.focused) fire('keyup', keyEvent(code))
  }
  function pointerUp(y: number): void {
    pressing = button!.real
    button = null
    fire('pointerup', at(y, 0))
    fire('click', { ...at(y, 0), detail: 1 })
    pressing = false
  }

  /** pasokon stops being ready, or is ready again. */
  function turn(): void {
    ready = !ready
    const quiet = surface.inputError === null
    if (!ready && surface.busy === 'handing' && !host.handing) counts.drains++
    host.setHealth(ready ? 'ok' : chance(2) ? 'blocked' : 'checking')
    if (quiet && surface.inputError !== null) counts.said++
  }

  const moves: (() => void)[] = [
    () => {
      const code = KEYS[chance(KEYS.length)]!
      if (!keys.has(code)) keyDown(code)
    },
    () => {
      if (keys.size && host.focused) fire('keydown', keyEvent(held(), true))
    },
    () => {
      if (keys.size) keyUp(held())
    },
    () => {
      if (button) return
      const y = somewhere()
      button = { real: y === ON_PICTURE && surface.space !== null && surface.space.lease.owner !== 'human' }
      canvas.focus()
      fire('pointerdown', at(y, 1))
    },
    () => {
      if (button) fire('pointermove', at(somewhere(), 1))
    },
    () => {
      if (button) pointerUp(somewhere())
    },
    // The Take Control button.
    () => {
      if (surface.busy || surface.store.lost || !surface.space || surface.space.lease.owner === 'human') return
      pressing = true
      void surface.takeControl()
      pressing = false
    },
    () => {
      if (surface.busy || surface.store.lost || surface.space?.lease.owner !== 'human') return
      if (chance(3) === 0) host.rateLimit(chance(3000))
      void surface.handBack('')
    },
    () => canvas.blur(),
    () => canvas.focus(),
    () => {
      host.cutOff(chance(2500), chance(3) === 0 ? 'rate_limited' : 'timeout')
      void surface.store.refresh()
    },
    () => host.rateLimit(chance(3000)),
    () => host.failInput(chance(1500)),
    // Another view hands back, or an agent asks for help.
    () => {
      if (chance(3)) return
      const epoch = host.app.lease.epoch + 1
      host.change({ lease: host.app.lease.owner === 'human' ? agentLease(epoch) : askingLease(epoch) })
    },
    () => {
      if (chance(2) === 0) host.busy(chance(2000))
    },
    ...(health ? [turn, turn, turn] : [])
  ]

  await wait(10)
  await wait(10)
  for (let step = 0; step < STEPS; step++) {
    // Keys come first in half the steps: most of what can go wrong needs one held.
    moves[chance(2) ? chance(3) : chance(moves.length)]!()
    // The person looks back at the desktop, and away, while a hand back is on its way.
    if (surface.busy === 'handing' && chance(3) === 0) {
      canvas.focus()
      canvas.blur()
    }
    if (health && surface.busy === 'handing' && chance(3) === 0) turn()
    await settle()
    await wait(chance(400))
  }

  // Everything gets well, and the person lets go of all they hold. One more key press and release is
  // what a release given up on waits for; after that nothing may be down.
  host.heal()
  if (health) {
    // Not ready is enough to let everything go, whatever the person still holds and with no press.
    if (!ready) turn()
    await wait(1000)
    turn()
    for (let i = 0; i < 10; i++) await wait(1000)
    if (host.onSpace.size) wrong.push(`left down while pasokon was not ready: ${[...host.onSpace].join(' ')}`)
    turn()
  }
  for (let i = 0; i < 15; i++) await wait(1000)
  for (const code of [...keys]) keyUp(code)
  if (button) pointerUp(ON_PICTURE)
  await wait(1000)
  canvas.focus()
  keyDown('KeyZ')
  keyUp('KeyZ')
  for (let i = 0; i < 10; i++) await wait(1000)
  if (host.onSpace.size) wrong.push(`left down on the Space: ${[...host.onSpace].join(' ')}`)
  surface.dispose()
  return { wrong, ...counts }
}

test('seeded sessions: nothing stays down, nothing is sent out of turn, and only a press takes control', async () => {
  const bad: string[] = []
  const total = { inputs: 0, takes: 0, handBacks: 0 }
  for (const seed of SEEDS) {
    const { wrong, inputs, takes, handBacks } = await session(seed)
    if (wrong.length) bad.push(`seed ${seed}: ${wrong[0]}`)
    total.inputs += inputs
    total.takes += takes
    total.handBacks += handBacks
  }
  assert.deepEqual(bad, [])
  // Sessions that did little would prove little.
  assert.ok(total.inputs > 3 * SEEDS.length, `inputs ${total.inputs}`)
  assert.ok(total.takes > SEEDS.length, `takes ${total.takes}`)
  assert.ok(total.handBacks > SEEDS.length / 4, `hand backs ${total.handBacks}`)
})

test('seeded sessions with pasokon going and coming: while not ready only releases go, and nothing stays down', async () => {
  const bad: string[] = []
  const total = { freed: 0, said: 0, drains: 0, handBacks: 0 }
  for (let seed = 1; seed <= 300; seed++) {
    const { wrong, freed, said, drains, handBacks } = await session(seed, { health: true })
    if (wrong.length) bad.push(`seed ${seed}: ${wrong[0]}`)
    total.freed += freed
    total.said += said
    total.drains += drains
    total.handBacks += handBacks
  }
  assert.deepEqual(bad, [])
  // Releases sent while not ready, typing lost and said, hand backs cut across: all have to happen.
  assert.ok(total.freed > 100, `releases sent while not ready ${total.freed}`)
  assert.ok(total.said > 15, `typing said to be lost ${total.said}`)
  assert.ok(total.drains > 30, `drains cut across ${total.drains}`)
  assert.ok(total.handBacks > 75, `hand backs ${total.handBacks}`)
})
