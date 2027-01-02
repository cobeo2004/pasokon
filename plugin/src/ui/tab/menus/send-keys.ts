// The Send keys menu: chords this computer or Orca would take for itself.

import type { Space } from '../../../protocol.ts'
import { createMenu, type MenuItem } from '../../view/elements/menu.ts'
import type { Surface } from '../../view/surface/surface.ts'
import { reachOf } from './reason.ts'
import { sendKeyItems } from './send-keys-model.ts'

export function createSendKeys(surface: Surface) {
  const menu = createMenu({ label: 'Send keys' })

  return {
    menu,
    items(space: Space | null): MenuItem[] {
      return sendKeyItems(space, reachOf(surface)).map(({ events, ...item }) => ({
        ...item,
        run: () => {
          surface.sendKeys(events)
          surface.canvas.focus({ preventScroll: true })
        }
      }))
    }
  }
}
