// What counts as having opened the external viewer, once Orca answers.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import type { Lease, Space } from '../../../protocol.ts'
import { done } from '../../core/result.ts'
import { useFakeDocument, type FakeElement } from '../../testing/fake-dom.ts'
import { settle } from '../../testing/fake-clock.ts'
import { agentLease, askingLease, humanLease, space } from '../../testing/snapshots.ts'
import type { Surface } from '../surface/surface.ts'
import { createSpaceMenu } from './space-menu.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

/**
 * Presses Open External Viewer on a Space under `before`, lets it become `after`, then has Orca give
 * `answer`. Says whether the viewer counts as opened, and what the failure line reads.
 */
async function open(before: Lease, after: Lease, answer: { opened: boolean; reason?: string } = { opened: true }) {
  const waiting: ((value: unknown) => void)[] = []
  const surface = {
    document: fake.document,
    ready: true,
    store: { lost: false },
    externalOpened: false,
    request: () => Promise.resolve(done({ url: 'http://127.0.0.1:9/x/', expiresAt: Date.now() + 60_000 })),
    openExternal: () => new Promise((resolve) => waiting.push(resolve))
  }
  const made = createSpaceMenu(surface as unknown as Surface, { remove: false, rest: () => {} })
  const menu = made.menu as unknown as FakeElement
  fake.document.body.append(menu)
  made.update(space('app', { lease: before }))
  const [button, list] = menu.children as [FakeElement, FakeElement]
  button.click()
  await settle()
  list.children[0]!.click()
  made.update(space('app', { lease: after }) as Space)
  waiting[0]!(answer)
  await settle()
  return [surface.externalOpened, (made.failure as unknown as FakeElement).textContent]
}

test('under the same lease, or one the person has just taken, it counts as opened', async () => {
  assert.deepEqual(await open(agentLease(1), agentLease(1)), [true, ''])
  assert.deepEqual(await open(agentLease(1), humanLease(2)), [true, ''])
  assert.deepEqual(await open(askingLease(2), humanLease(3)), [true, ''])
})

test('a lease that moved in any other way has closed the viewer', async () => {
  assert.deepEqual(await open(humanLease(3), agentLease(4)), [false, ''])
  assert.deepEqual(await open(askingLease(2), agentLease(3)), [false, ''])
  // Handed back and taken again while Orca was asking.
  assert.deepEqual(await open(humanLease(3), humanLease(5)), [false, ''])
})

test('a browser the person chose not to open says nothing; another refusal is said', async () => {
  assert.deepEqual(await open(agentLease(1), agentLease(1), { opened: false, reason: 'cancelled' }), [false, ''])
  assert.deepEqual(await open(agentLease(1), agentLease(1), { opened: false }), [false, "Couldn't open the browser."])
})
