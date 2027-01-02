// The whole panel with credentials on: the focused workspace is `docs`, and the requests a test
// answers are the credential ones.

import type { Credential, Snapshot, Vault } from '../../protocol.ts'
import type { FakeElement, fakeDocument } from './fake-dom.ts'
import { press, seen, withClass } from './fake-surface.ts'
import { panelPage } from './panel-page.ts'
import { snapshot } from './snapshots.ts'

export const vault = (over: Partial<Vault> = {}): Vault => ({ state: 'ok', rev: 1, approvals: [], grants: 0, leftOver: [], ...over })
export const listOf = (...credentials: Credential[]) => ({ ok: true, value: { credentials } })
export const refusal = (message: string) => ({ ok: false, error: { code: 'backend_failed', message, details: [], output: false } })
export const DOCS = { id: 'ws-docs', name: 'docs', local: true }

export async function credentialsPage(document: ReturnType<typeof fakeDocument>, over: Partial<Snapshot> = {}) {
  const page = await panelPage(document, snapshot(1, { vault: vault(), focused: DOCS, ...over }))
  const view = () => page.part('pk-credentials')
  const named = (name: string) => document.body.all((node) => node.getAttribute('aria-label') === name && seen(node))[0]
  const opener = () => document.body.all((node) => node.className.includes('pk-credentials-open'))[0]!

  return {
    ...page,
    opener,
    view,
    /** The button with this accessible name. */
    named,
    rowNames: () => withClass(document.body, 'pk-credential-name').map((node) => node.textContent),
    titles: () => view()?.all((node) => node.tagName === 'h3' && seen(node)).map((node) => node.textContent) ?? [],
    said: () => page.part('pk-news').textContent,
    focused: () => document.activeElement as FakeElement,
    /** The requests of this name, as they were sent. */
    sent: (name: string) => page.calls.filter((call) => call[0] === name).map((call) => call[1]),
    /** Opens the view and gives it this list. */
    async open(...credentials: Credential[]): Promise<void> {
      press(opener())
      await page.answer(listOf(...credentials))
    }
  }
}

export type CredentialsPage = Awaited<ReturnType<typeof credentialsPage>>
