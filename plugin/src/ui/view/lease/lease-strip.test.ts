// What the strip's live regions hold as the shown Space changes.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import type { Space } from '../../../protocol.ts'
import { useFakeDocument, type FakeElement } from '../../testing/fake-dom.ts'
import { agentLease, askingLease, humanLease, space } from '../../testing/snapshots.ts'
import type { Surface } from '../surface.ts'
import { createLeaseStrip } from './lease-strip.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

function setUp(first: Space) {
  let changed = () => {}
  const surface = {
    space: first as Space | null,
    busy: null,
    locale: 'en-AU',
    store: { lost: false },
    externalOpened: false,
    leaseError: null,
    onChange: (run: () => void) => ((changed = run), () => {})
  }
  const strip = createLeaseStrip(surface as unknown as Surface)
  const [polite, urgent] = strip.announcers as unknown as [FakeElement, FakeElement]
  return {
    words: () => [polite.textContent, urgent.textContent],
    show(next: Space | null) {
      surface.space = next
      changed()
    }
  }
}

const asks = space('app', { lease: askingLease() })

test('the words stay while the same Space is shown', () => {
  const strip = setUp(asks)
  const said = strip.words()
  assert.match(said[1]!, /^Claude needs you/)
  strip.show({ ...asks })
  assert.deepEqual(strip.words(), said)
})

test('with no Space shown, or another, the words go and nothing new is said for it', () => {
  for (const next of [null, space('docs', { lease: agentLease() })]) {
    const strip = setUp(asks)
    strip.show(next)
    assert.deepEqual(strip.words(), ['', ''])
  }
})

test('another Space that is asking is still announced', () => {
  const strip = setUp(asks)
  strip.show(space('docs', { lease: askingLease() }))
  assert.match(strip.words()[1]!, /^Claude needs you/)
})

test('a new announcement leaves only itself to be read, in whichever region it goes', () => {
  const strip = setUp(asks)
  strip.show(space('app', { lease: humanLease(3) }))
  assert.match(strip.words()[0]!, /^You're in control/)
  assert.equal(strip.words()[1], '', 'the request is no longer said')
  strip.show(space('app', { lease: askingLease(4) }))
  assert.equal(strip.words()[0], '', 'nor what was said of the control')
  assert.match(strip.words()[1]!, /^Claude needs you/)
})
