// What one of the sidebar's parts needs of a surface: a Snapshot a test changes, requests it answers
// by hand, and a clock it moves.

import type { Snapshot } from '../../protocol.ts'
import type { Surface } from '../view/surface/surface.ts'
import { fakeClock, settle } from './fake-clock.ts'
import type { FakeElement, fakeDocument } from './fake-dom.ts'
import { snapshot } from './snapshots.ts'

export function fakeSurface(document: ReturnType<typeof fakeDocument>, first: Snapshot | null = snapshot(1)) {
  const clock = fakeClock()
  const cancels = new Map<number, () => void>()
  let timers = 0
  document.defaultView.setTimeout = ((run: () => void, ms: number) => {
    cancels.set(++timers, clock.setTimer(run, ms))
    return timers
  }) as typeof document.defaultView.setTimeout
  document.defaultView.clearTimeout = ((timer: number) => cancels.get(timer)?.()) as typeof document.defaultView.clearTimeout

  const calls: [string, any][] = []
  const waiting: ((answer: unknown) => void)[] = []
  const surface = {
    document,
    locale: 'en-AU',
    store: { snapshot: first, lost: false },
    /** As the real one has it. Left out, it would turn everything off with no type error. */
    get ready() {
      return this.store.snapshot?.health.state === 'ok'
    },
    request(name: string, input: unknown) {
      calls.push([name, input])
      return new Promise((resolve) => waiting.push(resolve))
    }
  }

  return {
    surface: surface as unknown as Surface,
    store: surface.store,
    clock,
    calls,
    /** Answers the oldest request still waiting. A rejected promise stands for one that was lost. */
    async answer(value: unknown): Promise<void> {
      waiting.shift()!(value)
      await settle()
    }
  }
}

/** A press with no pointer, as a key or a screen reader makes. */
export function press(button: FakeElement): void {
  button.focus()
  button.dispatch('click', { detail: 0 })
}

/** True when neither this element nor anything around it is hidden. */
export function seen(node: FakeElement): boolean {
  for (let at: FakeElement | null = node; at; at = at.parent) if (at.hidden) return false
  return true
}

/** The buttons on show that read this. */
export const buttons = (root: FakeElement, label: string) =>
  root.all((node) => node.tagName === 'button' && node.textContent === label && seen(node))

/** True when any element under this one, or this one, still holds the text anywhere. */
export function holds(node: FakeElement, text: string): boolean {
  const own = Object.entries(node)
    .filter(([key]) => key !== 'parent' && key !== 'ownerDocument' && key !== 'children')
    .flatMap(([, value]) => (value instanceof Map ? [...value.values()] : value && typeof value === 'object' ? Object.values(value) : [value]))
  return own.some((value) => typeof value === 'string' && value.includes(text)) || node.children.some((child) => holds(child, text))
}

export const off = (node: FakeElement) => node.getAttribute('aria-disabled') === 'true'

/** Everything with this class that is on show. */
export const withClass = (root: FakeElement, name: string) =>
  root.all((node) => node.className.split(' ').includes(name) && seen(node))

/** The text on show of each element with this class. */
export const read = (root: FakeElement, name: string) => withClass(root, name).map((node) => node.textContent)
