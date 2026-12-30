import { assert, test } from 'orca/testing'
import type { Lease, Space } from '../../../protocol.ts'
import { agentLease, askingLease, humanLease, space } from '../../testing/snapshots.ts'
import { announcement, stripModel } from './lease-model.ts'

const strip = (lease: Lease, over: Partial<Space> = {}, busy: 'taking' | 'handing' | null = null) =>
  stripModel({ space: space('app', { lease, ...over }), busy, locale: 'en-GB' })!

const buttons = (model: NonNullable<ReturnType<typeof stripModel>>) =>
  [model.take, model.handBack].filter((button) => button !== null).map((button) => button.label)

const busyAgent: Lease = { owner: 'agent', epoch: 1, agent: { label: 'Claude', lastActionAt: 0 } }

test('the rows of the takeover table', () => {
  const none = strip(agentLease())
  assert.deepEqual([none.tone, none.text, buttons(none)], ['muted', 'No agent active', ['Take Control']])
  const active = strip(busyAgent)
  assert.deepEqual([active.tone, active.text, buttons(active)], ['muted', 'Claude is in control', ['Take Control']])
  const asks = strip({ ...(askingLease() as Extract<Lease, { owner: 'agent_requested_human' }>), expiresAt: new Date(2026, 11, 30, 14, 35).getTime() })
  assert.deepEqual(
    [asks.tone, asks.text, asks.reason, asks.waits, buttons(asks)],
    ['warning', 'Claude needs you', 'Sign in', 'Waits until 14:35', ['Take Control', 'Hand Back']]
  )
  const human = strip(humanLease())
  assert.deepEqual(
    [human.tone, human.text, buttons(human)],
    ['primary', "You're in control", ['Hand Back']]
  )
  const waiting = strip({ owner: 'human', epoch: 2, since: 0, request: { agentLabel: 'Claude', reason: 'Sign in', waiting: true } })
  assert.equal(waiting.text, "You're in control. Claude asked: Sign in")
  const timedOut = strip({ owner: 'human', epoch: 2, since: 0, request: { agentLabel: 'Claude', reason: 'Sign in', waiting: false } })
  assert.equal(timedOut.text, "You're in control. Claude stopped waiting")
})

test('a pressed button shows its busy text, and neither can be pressed meanwhile', () => {
  assert.deepEqual(strip(agentLease(), {}, 'taking').take, { label: 'Taking control…', disabled: true })
  const handing = strip(askingLease(), {}, 'handing')
  assert.deepEqual(handing.handBack, { label: 'Handing back…', disabled: true })
  assert.deepEqual(handing.take, { label: 'Take Control', disabled: true })
})

test('with the note box open, only the button that sends the note says it is handing back', () => {
  const model = stripModel({ space: space('app', { lease: humanLease() }), busy: 'handing', locale: 'en', noteOpen: true })!
  assert.deepEqual(model.handBack, { label: 'Hand Back', disabled: true })
})

test('while contact is lost neither button can be pressed, and the labels stay', () => {
  for (const lease of [agentLease(), askingLease(), humanLease()]) {
    const model = stripModel({ space: space('app', { lease }), busy: null, locale: 'en', lost: true })!
    const shown = [model.take, model.handBack].filter((button) => button !== null)
    assert.deepEqual(buttons(model), buttons(strip(lease)), lease.owner)
    assert.ok(shown.every((button) => button.disabled), lease.owner)
  }
})

test('hidden while the Space is down and only agents are involved', () => {
  const down = { status: { kind: 'stopped' } } as const
  assert.equal(stripModel({ space: space('app', down), busy: null, locale: 'en' }), null)
  assert.equal(stripModel({ space: null, busy: null, locale: 'en' }), null)
  assert.ok(strip(humanLease(), down))
  assert.ok(strip(askingLease(), down))
})

test('a lease change is announced politely once, and a request assertively once', () => {
  const heard = new Map<string, number>()
  const hear = (lease: Lease) => announcement(heard, space('app', { lease }))
  assert.equal(hear(agentLease(1)), null, 'what was already so is not news')
  assert.deepEqual(hear(humanLease(2)), { urgent: false, text: "You're in control. Agents can't click or type until you hand back." })
  assert.equal(hear(humanLease(2)), null)
  assert.deepEqual(hear(askingLease(3)), { urgent: true, text: 'Claude needs you. Sign in' })
  assert.equal(hear(askingLease(3)), null)
  assert.deepEqual(hear(agentLease(4)), { urgent: false, text: 'No agent active' })
})

test('a request already waiting when the surface opens is announced', () => {
  const heard = new Map<string, number>()
  assert.deepEqual(announcement(heard, space('app', { lease: askingLease(7) })), { urgent: true, text: 'Claude needs you. Sign in' })
  assert.equal(announcement(heard, null), null)
})

test('while pasokon is not ready, Take Control cannot be pressed and Hand Back can', () => {
  const unready = (lease: Lease) => stripModel({ space: space('app', { lease }), busy: null, locale: 'en-GB', ready: false })!
  assert.deepEqual(unready(agentLease()).take, { label: 'Take Control', disabled: true })
  const asks = unready(askingLease())
  assert.deepEqual([asks.take!.disabled, asks.handBack!.disabled], [true, false])
  assert.equal(unready(humanLease()).handBack!.disabled, false)
})
