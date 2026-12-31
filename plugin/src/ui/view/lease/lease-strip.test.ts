// What the strip's live regions hold as the shown Space changes, and what Take Control does.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import { useFakeDocument, type FakeElement } from '../../testing/fake-dom.ts'
import { settle } from '../../testing/fake-clock.ts'
import { agentLease, askingLease, humanLease, space } from '../../testing/snapshots.ts'
import { enter, setUp } from '../../testing/strip-rig.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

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

// Enter clicks Hand Back as it goes down, and what is then held goes to the note that opened.
test('an Enter still held from Hand Back types nothing into the note, and Command sends nothing', () => {
  const strip = setUp(space('app', { lease: humanLease(2) }))
  strip.openNote()
  assert.equal(enter(strip.note, true), true)
  assert.equal(enter(strip.note, true, true), true)
  assert.deepEqual(strip.handedBack, [])
})

test('once that Enter is let go, a held Enter types its blank lines', () => {
  for (const letGo of [
    (note: FakeElement) => void note.dispatch('keyup', { key: 'Enter' }),
    (note: FakeElement) => void enter(note, false) // the keyup went elsewhere: a fresh press says as much
  ]) {
    const strip = setUp(space('app', { lease: humanLease(2) }))
    strip.openNote()
    letGo(strip.note)
    assert.equal(enter(strip.note, false), false)
    assert.equal(enter(strip.note, true), false)
  }
})

test('the note opened again waits for the Enter again', () => {
  const strip = setUp(space('app', { lease: humanLease(2) }))
  strip.openNote()
  enter(strip.note, false)
  strip.openNote()
  assert.equal(enter(strip.note, true), true)
})

test('a fresh Command+Enter still hands back', () => {
  const strip = setUp(space('app', { lease: humanLease(2) }))
  strip.openNote()
  strip.note.value = 'done'
  assert.equal(enter(strip.note, false, true), true)
  assert.deepEqual(strip.handedBack, ['done'])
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

const WHY = 'The computer did not answer.'
const LOST = 'Something went wrong with this computer.'

/** A strip with the person at it: in the open note, or on Take Control. */
function atStrip(where: 'note' | 'strip') {
  const strip = setUp(where === 'note' ? space('app', { lease: humanLease(2) }) : asks)
  if (where === 'note') strip.openNote()
  else strip.press()
  return strip
}

for (const where of ['note', 'strip'] as const) {
  test(`why it failed is brought into view in the ${where}, once the lines that come with it are there`, async () => {
    const strip = atStrip(where)
    const said = strip.say({ leaseError: WHY })
    assert.deepEqual(strip.scrolled, [], 'not while the others are still to draw')
    await said
    assert.deepEqual(strip.scrolled, [where])
    await strip.say({})
    assert.deepEqual(strip.scrolled, [where], 'nothing new, nothing moved')
  })

  test(`why it failed is brought into view again when the line about lost typing comes under the ${where}`, async () => {
    const strip = atStrip(where)
    await strip.say({ leaseError: WHY })
    await strip.say({ inputError: LOST })
    assert.deepEqual(strip.scrolled, [where, where])
    await strip.say({})
    assert.deepEqual(strip.scrolled, [where, where], 'the line is not new twice')
  })

  test(`with the focus outside the strip, the reason in the ${where} moves nothing`, async () => {
    const strip = atStrip(where)
    fake.document.activeElement = fake.document.body
    await strip.say({ leaseError: WHY })
    await strip.say({ inputError: LOST })
    assert.deepEqual(strip.scrolled, [])
  })
}

test('the note that opens is brought into view once the lines above it are drawn', async () => {
  const strip = setUp(space('app', { lease: humanLease(2) }))
  let scrolled = 0
  strip.note.scrollIntoView = () => void scrolled++
  strip.openNote()
  assert.equal(scrolled, 0, 'not while the others are still to draw')
  await settle()
  assert.equal(scrolled, 1)
})
