// The whole full tab on a page, for tests of how `tab.ts` joins its parts.

import type { Snapshot } from '../../protocol.ts'
import { startTab } from '../tab/tab.ts'
import { settle } from './fake-clock.ts'
import type { FakeElement, fakeDocument } from './fake-dom.ts'
import { buttons, withClass } from './fake-surface.ts'
import { pageHost, type Browser } from './page-host.ts'

/** A `.pasokon` file that names this computer. */
export const naming = (spaceId: string) => JSON.stringify({ version: 1, spaceId })

export async function tabPage(document: ReturnType<typeof fakeDocument>, first: Snapshot, browser?: Browser) {
  const host = pageHost(document, first, browser)
  startTab({ orca: host.orca, document: document as never })
  await settle()
  await host.file(naming('app'))

  const body = document.body
  return {
    ...host,
    button: (label: string, under: FakeElement = body) => buttons(under, label)[0]!,
    part: (name: string) => withClass(body, name)[0]!,
    /** The computer's name in the toolbar. */
    name: () => body.all((node) => node.className === 'pk-tab-name')[0]!
  }
}
