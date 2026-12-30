// What both fixture pages do: the shared screen and lease strip on the fixture worker. Slices 2 and 3
// put the real panel and full tab in their place. The menu is here so that `menu.ts`, `confirm.ts`
// and the external viewer note can be tried.

import { createConfirm } from '../../src/ui/view/elements/confirm.ts'
import { el, setText } from '../../src/ui/view/elements/el.ts'
import { createLeaseStrip } from '../../src/ui/view/lease/lease-strip.ts'
import { createMenu, type MenuItem } from '../../src/ui/view/elements/menu.ts'
import { createScreen } from '../../src/ui/view/screen/screen.ts'
import { createSurface, type Choose } from '../../src/ui/view/surface.ts'
import { confirmText, LOST } from '../../src/ui/view/words.ts'

/** `nothing` says why there is no Space to show, from the tab's file. */
export function startPage(kind: 'panel' | 'tab', choose: Choose, nothing: (file: string | null | undefined) => string): void {
  const surface = createSurface({ kind, orca, document, choose })
  const name = el('h1', { class: 'fx-name' })
  const why = el('p', { class: 'pk-line' })
  const logs = el('pre', { class: 'fx-logs', hidden: true })
  const screen = createScreen(surface, {
    onLogs: async (spaceId) => {
      const result = await surface.request('space.logs', { spaceId })
      setText(logs, result.ok ? result.value.lines.join('\n') : result.error.message)
      logs.hidden = false
    }
  })
  const strip = createLeaseStrip(surface)
  const confirm = createConfirm()
  const menu = createMenu({ label: 'More' })

  /** The external viewer's address, asked for as the menu opens so the press can open it at once. */
  let external: { spaceId: string; url: string } | null = null
  /** The Space a question is open about. */
  let asking: string | null = null

  function items(): MenuItem[] {
    const space = surface.space
    if (!space) return []
    return [
      {
        id: 'external',
        label: 'Open External Viewer',
        detail: 'Closes when you hand back. Open it again to watch.',
        disabled: external?.spaceId === space.id ? null : 'Preparing…',
        run: () => {
          void surface.openExternal(external!.url)
          surface.externalOpened = true
        }
      },
      {
        id: 'clipboard',
        label: 'Send my clipboard to this computer',
        disabled: space.lease.owner === 'human' ? null : 'Take control first',
        run: () => void surface.request('clipboard.send', { spaceId: space.id })
      },
      {
        id: 'stop',
        label: 'Stop…',
        disabled: space.status.kind === 'running' ? null : 'It is not running',
        run: () => {
          asking = space.id
          confirm.ask({
            ...confirmText('stop', space),
            opener: menu.button,
            onAnswer: (yes) => {
              asking = null
              if (yes) void surface.request('space.run', { spaceId: space.id, op: 'stop' })
            }
          })
        }
      }
    ]
  }

  // Focus comes before any way of opening it, pointer or keys.
  menu.button.addEventListener('focus', async () => {
    const spaceId = surface.space?.id
    if (!spaceId) return
    const result = await surface.request('external.prepare', { spaceId })
    external = result.ok ? { spaceId, url: result.value.url } : null
    menu.update(items())
  })

  function render(): void {
    const space = surface.space
    if (asking && asking !== space?.id) confirm.cancel()
    setText(name, space?.name ?? 'pasokon')
    menu.element.hidden = !space
    screen.element.hidden = !space
    why.hidden = Boolean(space)
    const { lost, snapshot } = surface.store
    setText(why, space ? '' : lost ? LOST : snapshot ? nothing(surface.file) : 'Loading…')
    menu.update(items())
  }

  document.body.append(
    el('header', { class: 'fx-head' }, name, menu.element),
    confirm.element,
    strip.element,
    screen.element,
    why,
    logs
  )
  surface.onChange(render)
  render()
}
