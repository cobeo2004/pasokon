import { afterEach, assert, beforeEach, test } from 'orca/testing'
import type { InputEvent } from '../../../protocol.ts'
import { sendKeysFor } from '../../core/input/send-keys.ts'
import { useFakeDocument } from '../../testing/fake-dom.ts'
import { humanLease, space } from '../../testing/snapshots.ts'
import type { Surface } from '../../view/surface/surface.ts'
import { createSendKeys } from './send-keys.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

test('choosing a chord sends its events, then gives the focus back to the canvas', () => {
  const done: (readonly InputEvent[] | 'focus')[] = []
  const surface = {
    space: space('app', { lease: humanLease() }),
    controlling: true,
    ready: true,
    busy: null,
    store: { lost: false },
    canvas: { focus: () => void done.push('focus') },
    sendKeys: (events: readonly InputEvent[]) => (done.push(events), true)
  }
  const sendKeys = createSendKeys(surface as unknown as Surface)
  sendKeys.items(surface.space)[5]!.run()
  assert.deepEqual(done, [sendKeysFor('linux')[5]!.events, 'focus'])
  assert.deepEqual(sendKeys.items(null), [])
})
