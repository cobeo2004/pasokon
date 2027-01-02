// The whole sidebar panel on a page, for tests of how `panel.ts` joins its parts.

import type { Snapshot } from '../../protocol.ts'
import { startPanel } from '../panel/panel.ts'
import { settle } from './fake-clock.ts'
import type { FakeElement, fakeDocument } from './fake-dom.ts'
import { buttons, press, seen, withClass } from './fake-surface.ts'
import { pageHost, type Browser } from './page-host.ts'

export async function panelPage(document: ReturnType<typeof fakeDocument>, first: Snapshot, browser?: Browser) {
  const host = pageHost(document, first, browser)
  startPanel({ orca: host.orca, document: document as never })
  await settle()

  const body = document.body
  return {
    ...host,
    button: (label: string, under: FakeElement = body) => buttons(under, label)[0]!,
    part: (name: string) => withClass(body, name)[0]!,
    field: (id: string) => body.all((node) => node.id === id)[0]!,
    /** The name over the shown computer. */
    shown: () => body.all((node) => node.className.includes('pk-heading') && seen(node))[0]?.textContent ?? null,
    /** Picks a computer in the list, as a person does. */
    pick(id: string): void {
      press(body.all((node) => node.getAttribute('data-id') === id && node.className === 'pk-computer')[0]!)
    }
  }
}
