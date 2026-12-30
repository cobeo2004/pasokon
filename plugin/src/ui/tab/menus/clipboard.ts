// The Clipboard menu: it asks the worker to move the text, which never enters the page.

import type { Result, Space } from '../../../protocol.ts'
import { errorText, fail } from '../../core/result.ts'
import { createMenu, type MenuItem } from '../../view/elements/menu.ts'
import type { Surface } from '../../view/surface/surface.ts'
import { clipboardItems, clipboardOutcome, type ClipboardOp } from './clipboard-model.ts'

export function createClipboard(
  surface: Surface,
  {
    starting,
    ended
  }: {
    /** A request is on its way, so the items have changed. */
    starting: (spaceId: string) => void
    /** It was answered. The person may be looking at another computer by now. */
    ended: (spaceId: string, outcome: { text: string; failed: boolean }) => void
  }
) {
  const menu = createMenu({ label: 'Clipboard' })
  /** The Spaces with a request on its way. */
  const working = new Set<string>()

  async function run(op: ClipboardOp): Promise<void> {
    const spaceId = surface.space?.id
    if (!spaceId) return
    working.add(spaceId)
    starting(spaceId)
    // Opening the menu took the focus off the picture: typing goes on where it was.
    if (surface.controlling) surface.canvas.focus({ preventScroll: true })
    const answer: Promise<Result<{ bytes: number }>> = surface.request(`clipboard.${op}`, { spaceId })
    const result = await answer.catch(() => fail<{ bytes: number }>('backend_failed', errorText('backend_failed')))
    working.delete(spaceId)
    ended(spaceId, clipboardOutcome(op, result))
  }

  return {
    menu,
    items(space: Space | null): MenuItem[] {
      const flags = {
        controlling: surface.controlling,
        lost: surface.store.lost,
        ready: surface.ready,
        handing: surface.busy === 'handing',
        working: space !== null && working.has(space.id)
      }
      return clipboardItems(space, flags).map(({ op, ...item }) => ({ ...item, run: () => void run(op) }))
    }
  }
}
