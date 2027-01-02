// The New computer form on a page, for its tests: what was asked, started and said.

import type { Failure, Snapshot } from '../../protocol.ts'
import { createNewComputer } from '../panel/new-computer/new-computer.ts'
import type { FakeElement, fakeDocument } from './fake-dom.ts'
import { buttons, fakeSurface, press, read } from './fake-surface.ts'
import { snapshot } from './snapshots.ts'

export function formPage(document: ReturnType<typeof fakeDocument>, { takes = false } = {}) {
  const host = fakeSurface(document)
  const started: string[] = []
  const refusals: Failure[] = []
  const said: string[] = []
  const unsaid: string[] = []
  let closed = 0
  const made = createNewComputer(host.surface, {
    onStarted: (id) => void started.push(id),
    onClosed: () => void closed++,
    onRefused: (error) => (refusals.push(error), takes),
    say: (text) => void said.push(text),
    unsay: (text) => void unsaid.push(text)
  })
  const element = made.element as unknown as FakeElement
  document.body.append(element)
  made.update()
  const find = (id: string) => element.all((node) => node.id === id)[0]!
  const r = {
    ...host,
    made,
    element,
    started,
    refusals,
    said,
    /** What it asked to take out of the live region. */
    unsaid,
    /** How often it closed with the button that opens it not there to take the focus. */
    closed: () => closed,
    button: (label: string) => buttons(element, label)[0]!,
    name: () => find('pk-new-name'),
    address: () => find('pk-new-address'),
    token: () => find('pk-new-token'),
    form: () => element.all((node) => node.tagName === 'form')[0]!,
    open() {
      press(r.button('New computer'))
    },
    choose(where: 'docker' | 'remote') {
      for (const id of ['docker', 'remote']) find(`pk-where-${id}`).checked = id === where
      find(`pk-where-${where}`).dispatch('change')
    },
    fill(name: string, address = '', token = '') {
      r.name().value = name
      r.address().value = address
      r.token().value = token
    },
    key(key: string, on: FakeElement, init: Record<string, unknown> = {}) {
      on.focus()
      return on.dispatch('keydown', { key, ...init })
    },
    errors: () => read(element, 'pk-field-error'),
    refusal: () => read(element, 'pk-refused'),
    next(over: Partial<Snapshot>) {
      host.store.snapshot = snapshot(2, over)
      made.update()
    },
    lose() {
      host.store.lost = true
      made.update()
    }
  }
  return r
}
