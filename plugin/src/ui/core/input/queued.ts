// The pure parts of the input queue: what an event does to what is down, and how what waits is
// merged, counted and thinned.

import { LIMITS, type InputEvent } from '../../../protocol.ts'

const DRAG_POINTS = 8

export type Point = { x: number; y: number }
export type Release = (at: Point) => InputEvent
/** `drag` marks a move made while a button was held; those keep the shape of the path. */
export type Queued = { event: InputEvent; drag: boolean }

const sameMods = (a: readonly string[], b: readonly string[]) => a.length === b.length && a.every((m) => b.includes(m))

/** At most 8 of a batch's drag points, evenly spaced, the first and the last among them. */
export function thin(batch: Queued[]): InputEvent[] {
  const drags = batch.filter((item) => item.drag)
  if (drags.length <= DRAG_POINTS) return batch.map((item) => item.event)
  const step = (drags.length - 1) / (DRAG_POINTS - 1)
  const kept = new Set(Array.from({ length: DRAG_POINTS }, (_, i) => drags[Math.round(i * step)]))
  return batch.filter((item) => !item.drag || kept.has(item)).map((item) => item.event)
}

/** What a press or release does to what is down: its name, and for a press the up that lets it go. */
export function change(event: InputEvent): { id: string; release: Release | null } | null {
  if (event.kind === 'button') {
    const { button } = event
    const release: Release = ({ x, y }) => ({ kind: 'button', button, down: false, x, y, mods: [] })
    return { id: `button:${button}`, release: event.down ? release : null }
  }
  if (event.kind !== 'key') return null
  const { key, code } = event
  const release: Release = () => ({ kind: 'key', key, code, down: false, repeat: false, mods: [] })
  return { id: `key:${code}`, release: event.down ? release : null }
}

/** A press or a scroll: its loss is said, where movement and releases are made good. */
export const misses = (event: InputEvent) => event.kind === 'scroll' || Boolean(change(event)?.release)

/** Adds an event to what waits: into the last one for a move outside a drag, or a scroll alike. */
export function merge(queue: Queued[], event: InputEvent, drag: boolean): void {
  const last = queue.at(-1)
  if (event.kind === 'move' && !drag && last?.event.kind === 'move' && !last.drag) {
    last.event = event
  } else if (event.kind === 'scroll' && last?.event.kind === 'scroll' && sameMods(event.mods, last.event.mods)) {
    last.event = { ...event, dx: last.event.dx + event.dx, dy: last.event.dy + event.dy }
  } else {
    queue.push({ event, drag })
  }
}

/** How many queued items make the next batch of at most 64 events. */
export function batchLength(queue: readonly Queued[]): number {
  let events = 0
  let drags = 0
  let length = 0
  for (const item of queue) {
    const cost = item.drag && drags >= DRAG_POINTS ? 0 : 1
    if (events + cost > LIMITS.maxInputEvents) break
    events += cost
    if (item.drag) drags++
    length++
  }
  return length
}
