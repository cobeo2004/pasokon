// What the strip's live regions hold as the shown Space changes, and what Take Control does.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import type { Space } from '../../../protocol.ts'
import { useFakeDocument, type FakeElement } from '../../testing/fake-dom.ts'
import { agentLease, askingLease, humanLease, space } from '../../testing/snapshots.ts'
import type { Surface } from '../surface/surface.ts'
import { createLeaseStrip } from './lease-strip.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

function setUp(first: Space) {
  let changed = () => {}
  const handedBack: string[] = []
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
    onChange: (run: () => void) => ((changed = run), () => {}),
    handBack: (note: string) => (handedBack.push(note), new Promise(() => {}))
  }
  const strip = createLeaseStrip(surface as unknown as Surface)
  const [polite, urgent] = strip.announcers as unknown as [FakeElement, FakeElement]
  const element = strip.element as unknown as FakeElement
  const [handBack] = element.all((node) => node.className.includes('pk-hand-back'))
  const [note] = element.all((node) => node.tagName === 'textarea')
  const [take] = element.all((node) => node.className.includes('pk-take'))
  return {
    handedBack,
    note: note!,
    /** Hand Back pressed with a key: its click has `detail` 0. */
    openNote: () => void handBack!.dispatch('click', { detail: 0 }),
    take: take!,
    takes: () => takes,
    /** A press on Take Control, as a pointer makes one. */
    press() {
      take!.dispatch('pointerdown')
      take!.click()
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

test('a new announcement leaves only itself to be read, in whichever region it goes', () => {
  const strip = setUp(asks)
  strip.show(space('app', { lease: humanLease(3) }))
  assert.match(strip.words()[0]!, /^You're in control/)
  assert.equal(strip.words()[1], '', 'the request is no longer said')
  strip.show(space('app', { lease: askingLease(4) }))
  assert.equal(strip.words()[0], '', 'nor what was said of the control')
  assert.match(strip.words()[1]!, /^Claude needs you/)
})

/** A repeated or fresh Enter in the note, and whether it was kept from typing. */
const enter = (note: FakeElement, repeat: boolean, metaKey = false) =>
  note.dispatch('keydown', { key: 'Enter', repeat, metaKey }).defaultPrevented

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
