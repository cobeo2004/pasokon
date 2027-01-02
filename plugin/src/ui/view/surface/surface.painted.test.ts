// A surface opened on a computer the person already controls, before its first picture is painted.

import { assert, test } from 'orca/testing'
import { settle } from '../../testing/fake-clock.ts'
import { humanLease, space } from '../../testing/snapshots.ts'
import { hold, keyPress, rig } from '../../testing/surface-rig.ts'

test('until the first picture is painted nothing typed or pressed goes, then or later', async () => {
  const r = rig({ spaces: [space('app', { lease: humanLease(2) })] })
  r.holdPaint()
  await settle()
  await r.picture()
  assert.equal(r.surface.viewer.kind, 'connecting')
  assert.equal(r.surface.controlling, false)
  hold(r)
  r.surface.keyDown(keyPress('KeyA'))
  await r.clock.advance(1_000)
  assert.deepEqual(r.typed(), [])
  r.paint()
  await settle()
  assert.equal(r.surface.viewer.kind, 'live')
  assert.equal(r.surface.controlling, true)
  await r.clock.advance(1_000)
  assert.deepEqual(r.typed(), [])
  r.surface.keyDown(keyPress('KeyB'))
  await settle()
  assert.deepEqual(r.typed(), ['KeyB+'])
})
