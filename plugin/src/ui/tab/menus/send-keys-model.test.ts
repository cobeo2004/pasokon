import { assert, test } from 'orca/testing'
import type { Lease } from '../../../protocol.ts'
import { sendKeysFor } from '../../core/input/send-keys.ts'
import { agentLease, askingLease, humanLease, space } from '../../testing/snapshots.ts'
import { sendKeyItems } from './send-keys-model.ts'

const on = (guest: 'linux' | 'windows' | 'macos') => space('app', { guest, lease: humanLease() })
const flags = { controlling: true, lost: false, ready: true, handing: false }

test('each computer gets its own chords, which can be chosen in control', () => {
  const read = (guest: 'linux' | 'windows' | 'macos') => sendKeyItems(on(guest), flags).map((item) => [item.label, item.disabled, item.events])
  for (const guest of ['linux', 'windows', 'macos'] as const) {
    assert.deepEqual(read(guest), sendKeysFor(guest).map((entry) => [entry.label, null, entry.events]), guest)
  }
  assert.deepEqual(
    sendKeyItems(on('macos'), flags).map((item) => item.label),
    ['Command+W', 'Command+T', 'Command+N', 'Command+Q', 'Command+Tab']
  )
})

test('every item has an id of its own', () => {
  const ids = sendKeyItems(on('linux'), flags).map((item) => item.id)
  assert.equal(new Set(ids).size, ids.length)
})

test('without control each says to take it first, and without contact says that', () => {
  const reasons = (over: Partial<typeof flags>) => [...new Set(sendKeyItems(space('app'), { ...flags, ...over }).map((i) => i.disabled))]
  assert.deepEqual(reasons({ controlling: false }), ['Take control first'])
  assert.deepEqual(reasons({ controlling: false, lost: true }), ['Lost contact'])
  const off = space('app', { status: { kind: 'stopped' } })
  assert.equal(sendKeyItems(off, { ...flags, controlling: false })[0]!.disabled, 'Take control first')
})

test('one who has control is not told to take it, but why nothing can be sent', () => {
  const reasons = (lease: Lease, over: Partial<typeof flags> = {}) =>
    [...new Set(sendKeyItems(space('app', { lease }), { ...flags, controlling: false, ...over }).map((i) => i.disabled))]
  assert.deepEqual(reasons(humanLease()), ["The picture isn't live here"])
  assert.deepEqual(reasons(humanLease(), { handing: true }), ['Handing back…'])
  assert.deepEqual(reasons(askingLease()), ['Take control first'])
  assert.deepEqual(reasons(agentLease()), ['Take control first'])
})

test('while pasokon is not ready each says so, in control or not, and lost contact is said first', () => {
  const reasons = (over: Partial<typeof flags>) => [...new Set(sendKeyItems(on('linux'), { ...flags, ...over }).map((i) => i.disabled))]
  assert.deepEqual(reasons({ controlling: false, ready: false, handing: true }), ["pasokon isn't ready"])
  assert.deepEqual(reasons({ controlling: true, ready: false }), ["pasokon isn't ready"])
  assert.deepEqual(reasons({ controlling: false, ready: false, lost: true }), ['Lost contact'])
})

test('with no computer there is nothing to send', () => {
  assert.deepEqual(sendKeyItems(null, flags), [])
})
