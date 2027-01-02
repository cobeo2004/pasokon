// What a row's button does: Suspend at once, Stop after a question under its row.

import type { Space } from '../../../protocol.ts'
import { answered } from '../../core/result.ts'
import type { createConfirm } from '../../view/elements/confirm.ts'
import type { Surface } from '../../view/surface/surface.ts'
import { confirmText } from '../../view/words.ts'

export function createRowActions({
  surface,
  confirm,
  rest,
  say,
  computer,
  rowOf,
  update
}: {
  surface: Surface
  confirm: ReturnType<typeof createConfirm>
  /** Where a question withdrawn by itself leaves the focus. */
  rest: () => void
  say: (text: string) => void
  computer: (spaceId: string) => Space | undefined
  /** The element the row's question sits under. */
  rowOf: (spaceId: string) => HTMLElement
  /** Draws the list again. */
  update: () => void
}) {
  let closes = 0
  /** The row a question is about. */
  let asking: string | null = null
  const pending = new Set<string>()
  const failures = new Map<string, string>()

  async function act(spaceId: string, op: 'suspend' | 'stop'): Promise<void> {
    const since = closes
    pending.add(spaceId)
    failures.delete(spaceId)
    update()
    const result = await answered(surface.request('space.run', { spaceId, op }))
    pending.delete(spaceId)
    if (!result.ok) {
      // A list closed since had the row it was about, and the next one starts without it.
      if (since === closes) failures.set(spaceId, result.error.message)
      say(result.error.message)
    }
    update()
  }

  return {
    /** Computers whose answer has not come back. */
    pending,
    /** Why the last press was refused, by computer. */
    failures,
    get asking() {
      return asking
    },
    /** The list closed, and its rows' refusals with it. */
    closed(): void {
      closes++
      failures.clear()
    },
    press(spaceId: string, op: 'suspend' | 'stop', button: HTMLButtonElement): void {
      const space = computer(spaceId)
      if (!space) return
      if (op === 'suspend') return void act(spaceId, op)
      // The question sits under the row it is about.
      rowOf(spaceId).append(confirm.element)
      confirm.ask(
        {
          ...confirmText('stop', space),
          opener: button,
          onAnswer: (yes) => {
            asking = null
            if (yes) void act(spaceId, 'stop')
          }
        },
        rest
      )
      // Set afterwards: asking first answers any question still open, which clears this.
      asking = spaceId
    }
  }
}
