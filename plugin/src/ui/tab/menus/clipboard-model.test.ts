import { assert, test } from 'orca/testing'
import { done, fail } from '../../core/result.ts'
import { askingLease, agentLease, humanLease, space } from '../../testing/snapshots.ts'
import { clipboardItems, clipboardOutcome } from './clipboard-model.ts'

const flags = { controlling: true, lost: false, ready: true, handing: false, working: false }
const read = (over: Partial<typeof flags> = {}, on = space('app', { lease: humanLease() })) =>
  clipboardItems(on, { ...flags, ...over }).map((item) => [item.op, item.label, item.disabled])

const SEND = 'Send my clipboard to this computer'
const FETCH = "Copy this computer's clipboard to my Mac"
const both = (why: string | null) => [
  ['send', SEND, why],
  ['fetch', FETCH, why]
]

test('in control, both can be chosen', () => {
  assert.deepEqual(read(), both(null))
})

test('without control both say why, by who holds the computer and whatever its status', () => {
  const statuses = ['running', 'stopped', 'suspended', 'failed', 'busy'] as const
  const leases = [agentLease(), askingLease(), humanLease()]
  for (const kind of statuses) {
    const status =
      kind === 'suspended' ? { kind, why: 'idle' as const } : kind === 'failed' ? { kind, message: 'x' } : kind === 'busy' ? { kind, op: 'starting' as const } : { kind }
    for (const lease of leases) {
      const why = lease.owner === 'human' ? "The picture isn't live here" : 'Take control first'
      assert.deepEqual(read({ controlling: false }, space('app', { status, lease })), both(why), `${kind} ${lease.owner}`)
    }
  }
})

test('while one runs both say Working…', () => {
  assert.deepEqual(read({ working: true }), both('Working…'))
  assert.deepEqual(read({ working: true, controlling: false }), both('Working…'))
})

test('while pasokon is not ready both say so, though one is running', () => {
  assert.deepEqual(read({ ready: false, controlling: false, working: true }), both("pasokon isn't ready"))
})

test('while contact is lost both say so, as the items of More do', () => {
  assert.deepEqual(read({ lost: true, controlling: false, working: true }), both('Lost contact'))
})

test('a computer with no clipboard has no items, and neither has no computer', () => {
  const none = { teleport: false, clipboard: false, externalViewer: true, reset: true, suspend: true }
  assert.deepEqual(read({}, space('app', { can: none })), [])
  assert.deepEqual(clipboardItems(null, flags), [])
})

test('every result has its words', () => {
  const said = (op: 'send' | 'fetch', result: Parameters<typeof clipboardOutcome>[1]) => clipboardOutcome(op, result)
  assert.deepEqual(said('send', done({ bytes: 12 })), { text: "Sent. It stays on that computer's clipboard after you hand back.", failed: false })
  assert.deepEqual(said('fetch', done({ bytes: 1 })), { text: 'Copied', failed: false })
  assert.deepEqual(said('send', done({ bytes: 0 })), { text: 'Your clipboard has no text', failed: false })
  assert.deepEqual(said('fetch', done({ bytes: 0 })), { text: "That computer's clipboard has no text", failed: false })
  for (const op of ['send', 'fetch'] as const) {
    assert.deepEqual(said(op, fail('too_large', 'Anything else.')), { text: "That's over 1 MB", failed: true })
    assert.deepEqual(said(op, fail('backend_failed', 'The computer did not answer.')), {
      text: 'The computer did not answer.',
      failed: true
    })
  }
})
