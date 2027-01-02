// The credential form on a fake page: a focused workspace `docs`, a secret store in memory, requests
// a test answers by hand, and what the form tells the view. Every value a test uses is made up.

import { DRAFT_SECRETS, type Credential, type Snapshot } from '../../protocol.ts'
import { createCredentialForm } from '../panel/credentials/form.ts'
import { createVaultSecrets } from '../view/surface/vault-secrets.ts'
import { settle } from './fake-clock.ts'
import type { FakeElement, fakeDocument } from './fake-dom.ts'
import { buttons, fakeSurface, press, seen } from './fake-surface.ts'
import { snapshot } from './snapshots.ts'
import { vaultStore } from './vault-store.ts'

const DOCS: Snapshot['focused'] = { id: 'ws-docs', name: 'docs', local: true }

export function formRig(document: ReturnType<typeof fakeDocument>, focused: Snapshot['focused'] = DOCS) {
  const fake = fakeSurface(document, snapshot(1, { focused }))
  const store = vaultStore()
  let made = 0
  Object.assign(fake.surface, { vault: createVaultSecrets(store, () => 1_000_000, (bytes) => void bytes.fill(++made)) })
  const said: string[] = []
  /** What the form told the view. */
  const told: string[] = []
  const listed: { now: readonly Credential[] | null } = { now: [] }
  const form = createCredentialForm(fake.surface, {
    say: (text) => said.push(text),
    unsay() {},
    list: async () => listed.now,
    stale: () => told.push('stale'),
    saved: (name) => told.push(`saved ${name}`),
    left: () => told.push('left')
  })
  const open = form.open
  // What is saved is what the form opens over, until a test says otherwise.
  form.open = (saved) => {
    if (saved) listed.now = [saved]
    open(saved)
  }
  const root = form.element as unknown as FakeElement
  document.body.append(root)

  const all = (test: (node: FakeElement) => boolean) => root.all(test).filter(seen)
  const byId = (id: string) => root.all((node) => node.id === `pk-cred-${id}`)[0]!
  const radio = (group: string, value: string) =>
    root.all((node) => node.type === 'radio' && node.name === `pk-cred-${group}` && node.value === value)[0]!
  const rows = () => all((node) => node.className === 'pk-setting')
  const cell = (row: number, which: 'name' | 'value') =>
    rows()[row]!.all((node) => node.tagName === 'input')[which === 'name' ? 0 : 1]!

  return {
    ...fake,
    form,
    root,
    store,
    said,
    told,
    listed,
    byId,
    radio,
    rows,
    cell,
    settle,
    button: (label: string, nth = 0) => buttons(root, label)[nth]!,
    press: (label: string, nth = 0) => press(buttons(root, label)[nth]!),
    type(field: string | FakeElement, text: string): void {
      const input = typeof field === 'string' ? byId(field) : field
      input.value = text
      input.dispatch('input')
    },
    choose(group: 'kind' | 'scope' | 'policy', value: string): void {
      const input = radio(group, value)
      input.checked = true
      input.dispatch('change')
    },
    /** The text on show of every element with this class, that says something. */
    read: (name: string) => all((node) => node.className.split(' ').includes(name)).map((node) => node.textContent),
    problems: () => all((node) => node.className.includes('pk-error')).map((node) => node.textContent),
    /** The secrets of each draft now in the store. */
    drafts: () => DRAFT_SECRETS.flatMap((key) => (store.kept.has(key) ? [JSON.parse(store.kept.get(key)!).fields] : [])),
    /** A login that only needs Save. */
    fill(): void {
      this.type('name', 'Staging login')
      this.type('addresses', 'https://staging.example.com')
      this.type('password', 'made-up-password')
    },
    /** Saves, and waits for the request to go. */
    async save(): Promise<void> {
      press(buttons(root, 'Save')[0]!)
      await settle()
    }
  }
}

export type FormRig = ReturnType<typeof formRig>
