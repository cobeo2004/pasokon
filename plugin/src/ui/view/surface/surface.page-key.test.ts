// A whole surface whose worker has a new page key since the surface read it: what is held is let go
// once, the lease moves once, and input arrives in the order it would have.

import { assert, test } from 'orca/testing'
import type { InputEvent } from '../../../protocol.ts'
import { a, holding, rig } from '../../testing/control-rig.ts'
import { short } from '../../testing/fake-space.ts'

type Rig = Awaited<ReturnType<typeof rig>>

/** What the surface asks from now on: each input event, and each move of the lease. */
function asked(it: Rig): string[] {
  const log: string[] = []
  it.host.listen((name, input) => {
    if (name === 'viewer.input') log.push(...(input.events as InputEvent[]).map(short))
    if (name === 'lease.take' || name === 'lease.handBack') log.push(name)
  })
  return log
}

const count = (log: string[], name: string) => log.filter((entry) => entry === name).length

async function handBack(it: Rig): Promise<void> {
  const back = it.surface.handBack('')
  await it.host.wait(5000)
  assert.equal((await back).ok, true)
}

test('a hand back just after the key changed lets go of what is held once and moves the lease once', async () => {
  const it = await rig()
  await holding(it)
  const { epoch } = it.host.app.lease
  const log = asked(it)
  it.host.rekey()
  await handBack(it)
  const released = log.filter((entry) => !entry.startsWith('lease.'))
  assert.equal(released.length, 3, 'one release for each of the three held')
  assert.equal(new Set(released).size, 3)
  assert.deepEqual([...it.host.onSpace], [])
  assert.deepEqual(log.slice(3), ['lease.handBack', 'lease.handBack'], 'refused once, then answered')
  assert.deepEqual([it.host.app.lease.owner, it.host.app.lease.epoch], ['agent', epoch + 1])
})

/** Holding, a hand back, control again and a key. With `changed`, the key changes before each move. */
async function session(changed: boolean): Promise<string[]> {
  const it = await rig()
  const log = asked(it)
  await holding(it)
  if (changed) it.host.rekey()
  await handBack(it)
  if (changed) it.host.rekey()
  void it.surface.takeControl()
  await it.host.wait(5000)
  assert.ok(it.surface.controlling)
  it.surface.keyDown(a)
  it.surface.keyUp(a)
  await it.host.wait(1000)
  return log
}

test('input arrives in the same order with and without a changed key', async () => {
  const plain = await session(false)
  const changed = await session(true)
  assert.deepEqual([count(changed, 'lease.handBack'), count(changed, 'lease.take')], [2, 2])
  const once = changed.filter((entry, i) => !(entry.startsWith('lease.') && entry === changed[i - 1]))
  assert.deepEqual(once, plain)
  assert.ok(plain.length > 8, 'there was input to put in order')
})
