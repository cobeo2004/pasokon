// Input that had left when pasokon stopped being ready: what the person hears of it, by what it was
// and by what then became of it.

import { assert, test } from 'orca/testing'
import { a, at, holding, key, rig, SAID } from '../../testing/control-rig.ts'
import { agentLease } from '../../testing/snapshots.ts'

type Rig = Awaited<ReturnType<typeof rig>>

/** Sends it to a worker that will then fail it or refuse it, and leaves it unanswered. */
function send(it: Rig, how: 'fails' | 'is refused as too fast', act: (surface: Rig['surface']) => void): void {
  if (how === 'fails') it.host.failInput(100)
  else it.host.rateLimit(100)
  it.sent.length = 0
  act(it.surface)
  assert.equal(it.sent.length, 1, 'it is on its way')
}

async function settleDown(it: Rig): Promise<void> {
  for (let i = 0; i < 5; i++) await it.host.wait(1000)
}

for (const how of ['fails', 'is refused as too fast'] as const) {
  test(`what was on its way and what waited behind it are heard of once, when the first ${how}`, async () => {
    const it = await rig()
    const said: string[] = []
    it.surface.onChange(() => {
      const now = it.surface.inputError
      if (now !== null && now !== said.at(-1)) said.push(now)
    })
    send(it, how, (surface) => {
      for (const next of [a, key('b', 'KeyB')]) {
        surface.keyDown(next)
        surface.keyUp(next)
      }
    })
    it.host.setHealth('blocked')
    await settleDown(it)
    assert.deepEqual(said, [SAID])
  })

  const presses = {
    'a key press': (surface: Rig['surface']) => surface.keyDown(a),
    'a scroll': (surface: Rig['surface']) => surface.pointer({ kind: 'scroll', dx: 0, dy: 40, ...at })
  }
  for (const [name, act] of Object.entries(presses)) {
    test(`${name} on its way as pasokon stops being ready, which then ${how}, is said to be lost`, async () => {
      const it = await rig()
      send(it, how, act)
      it.host.setHealth('blocked')
      await settleDown(it)
      assert.equal(it.surface.inputError, SAID)
      assert.deepEqual([...it.host.onSpace], [])
    })
  }

  test(`nothing is said of a release on its way which then ${how}, and the key is let go`, async () => {
    const it = await rig()
    await holding(it)
    send(it, how, (surface) => surface.keyUp({ ...a, key: 'C', code: 'KeyC' }))
    it.host.setHealth('blocked')
    await settleDown(it)
    assert.equal(it.surface.inputError, null)
    assert.deepEqual([...it.host.onSpace], [])
  })

  test(`nothing is said of pointer movement on its way which then ${how}`, async () => {
    const it = await rig()
    send(it, how, (surface) => surface.pointer({ kind: 'move', ...at }))
    it.host.setHealth('blocked')
    await settleDown(it)
    assert.equal(it.surface.inputError, null)
  })

  test(`nothing is said of a press on its way which then ${how}, once the lease has moved`, async () => {
    const it = await rig()
    send(it, how, (surface) => surface.keyDown(a))
    it.host.setHealth('blocked')
    it.host.change({ lease: agentLease(it.host.app.lease.epoch + 1) })
    await settleDown(it)
    assert.equal(it.surface.inputError, null)
  })
}
