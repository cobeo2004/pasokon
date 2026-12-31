// A lease strip over a stand-in surface, and the parts of it a test reaches for. The test sets up the
// fake document first.

import type { Space } from '../../protocol.ts'
import type { Surface } from '../view/surface/surface.ts'
import { createLeaseStrip } from '../view/lease/lease-strip.ts'
import { settle } from './fake-clock.ts'
import type { FakeElement } from './fake-dom.ts'

export function setUp(first: Space) {
  let changed = () => {}
  const handedBack: string[] = []
  let takes = 0
  let answer = (): Promise<unknown> => new Promise(() => {})
  const surface = {
    ready: true,
    takeControl: async () => void takes++,
    space: first as Space | null,
    busy: null,
    locale: 'en-AU',
    store: { lost: false },
    externalOpened: false,
    leaseError: null as string | null,
    inputError: null as string | null,
    onChange: (run: () => void) => ((changed = run), () => {}),
    handBack: (note: string) => (handedBack.push(note), answer())
  }
  const strip = createLeaseStrip(surface as unknown as Surface)
  const [polite, urgent] = strip.announcers as unknown as [FakeElement, FakeElement]
  const element = strip.element as unknown as FakeElement
  const [handBack] = element.all((node) => node.className.includes('pk-hand-back'))
  const [note] = element.all((node) => node.tagName === 'textarea')
  const [take] = element.all((node) => node.className.includes('pk-take'))
  const [inNote, inStrip] = element.all((node) => node.className === 'pk-error')
  const [text] = element.all((node) => node.className === 'pk-strip-text')
  /** Which reason was brought into view, each time. */
  const scrolled: string[] = []
  inNote!.scrollIntoView = () => void scrolled.push('note')
  inStrip!.scrollIntoView = () => void scrolled.push('strip')
  return {
    scrolled,
    /** What the surface says of the last try, and of input, then lets what waits on it run. */
    async say(over: { leaseError?: string | null; inputError?: string | null }) {
      Object.assign(surface, over)
      changed()
      await settle()
    },
    handedBack,
    /** What a hand back does from now, and answers. */
    answerHandBack: (run: typeof answer) => void (answer = run),
    text: text!,
    note: note!,
    handBack: handBack!,
    /** Hand Back pressed with a key: its click has `detail` 0. */
    openNote: () => void handBack!.dispatch('click', { detail: 0 }),
    cancel: () => element.all((node) => node.tagName === 'button' && node.textContent === 'Cancel')[0]!.click(),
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

/** A repeated or fresh Enter in the note, and whether it was kept from typing. */
export const enter = (note: FakeElement, repeat: boolean, metaKey = false) =>
  note.dispatch('keydown', { key: 'Enter', repeat, metaKey }).defaultPrevented
