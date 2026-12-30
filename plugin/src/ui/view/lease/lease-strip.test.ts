// What the strip's live regions hold as the shown Space changes, and what Take Control does.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import type { Space } from '../../../protocol.ts'
import { useFakeDocument, type FakeElement } from '../../testing/fake-dom.ts'
import { agentLease, askingLease, space } from '../../testing/snapshots.ts'
import type { Surface } from '../surface.ts'
import { createLeaseStrip } from './lease-strip.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

function setUp(first: Space) {
  let changed = () => {}
  let takes = 0
  const surface = {
    ready: true,
    takeControl: async () => void takes++,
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
  const take = (strip.element as unknown as FakeElement).all((node) => node.className.includes('pk-take'))[0]!
  return {
    take,
    takes: () => takes,
    /** A press on Take Control, as a pointer makes one. */
    press() {
      take.dispatch('pointerdown')
      take.click()
    },
    setReady(ready: boolean) {
      surface.ready = ready
      changed()
    },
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

test('Take Control is disabled and takes nothing while pasokon is not ready', () => {
  const strip = setUp(asks)
  strip.setReady(false)
  assert.equal(strip.take.getAttribute('aria-disabled'), 'true')
  strip.press()
  assert.equal(strip.takes(), 0)
  strip.setReady(true)
  assert.equal(strip.take.getAttribute('aria-disabled'), 'false')
  strip.press()
  assert.equal(strip.takes(), 1)
})
