// Where the focus goes as the note closes: never to a button that what is typed next would press.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import type { Space } from '../../../protocol.ts'
import { done, fail } from '../../core/result.ts'
import { useFakeDocument } from '../../testing/fake-dom.ts'
import { settle } from '../../testing/fake-clock.ts'
import { agentLease, askingLease, humanLease, space } from '../../testing/snapshots.ts'
import { enter, setUp } from '../../testing/strip-rig.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

const movedOn = space('app', { lease: agentLease(3) })

/** The note, with the person in it, and then Command+Enter if a hand back is to answer as `run` does. */
async function noteWithFocus(run?: (show: (next: Space) => void) => Promise<unknown>) {
  const strip = setUp(space('app', { lease: humanLease(2) }))
  strip.openNote()
  assert.ok(fake.document.activeElement === strip.note)
  if (run) {
    strip.answerHandBack(() => run(strip.show))
    enter(strip.note, false, true)
    await settle()
  }
  return strip
}

// A space or Enter typed on a button presses it, and Take Control would send what follows to the computer.
test('a note closed by a lease that moved elsewhere leaves the focus on the words, not on a button', async () => {
  for (const before of [undefined, async () => fail('backend_failed', 'The computer did not answer.')]) {
    const strip = await noteWithFocus(before)
    strip.show(movedOn)
    assert.ok(fake.document.activeElement === strip.text)
    assert.equal(strip.text.tabIndex, -1)
  }
})

const elsewhere = space('docs', { lease: askingLease() })
const ok = () => done({ lease: agentLease(3) })
const stale = () => fail('stale_lease', 'moved on')

// The person may still be typing after Command+Enter: however their hand back closes the note, a
// space must not press Take Control. `next` is the Snapshot that comes before the answer, if one does.
for (const [when, next, result] of [
  ["a note closed by the person's own hand back", movedOn, ok],
  ['a note closed by another while its own hand back is on the way', movedOn, stale],
  ['a note whose hand back is answered ok before the Snapshot', null, ok],
  ['a note whose hand back is answered stale before the Snapshot', null, stale],
  ['a note closed as the strip moves on to another computer', elsewhere, ok]
] as const) {
  test(`${when} leaves the focus on the words`, async () => {
    const strip = await noteWithFocus(async (show) => (next && show(next), result()))
    assert.ok(fake.document.activeElement === strip.text)
  })
}

test('Cancel leads back to Hand Back, as it is the person’s own press', async () => {
  const strip = await noteWithFocus()
  strip.cancel()
  assert.ok(fake.document.activeElement === strip.handBack)
})

test('with the strip hidden as the note closes, the focus is left alone', async () => {
  const strip = await noteWithFocus()
  strip.show(space('app', { status: { kind: 'stopped' }, lease: agentLease(3) }))
  assert.equal(fake.document.activeElement, strip.note)
})
