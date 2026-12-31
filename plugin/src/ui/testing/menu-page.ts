// The Space menu on a page, for its tests.

import { assert } from 'orca/testing'
import type { Result, Space } from '../../protocol.ts'
import { createSpaceMenu } from '../view/space/space-menu.ts'
import type { Surface } from '../view/surface/surface.ts'
import { settle } from './fake-clock.ts'
import type { FakeElement, fakeDocument } from './fake-dom.ts'
import { space } from './snapshots.ts'

/** A surface whose requests a test answers by hand, and the menu placed on a page. */
export function menuPage(
  document: ReturnType<typeof fakeDocument>,
  {
    remove = true,
    on = space('app') as Space | null,
    ...options
  }: { remove?: boolean; on?: Space | null } & Partial<Parameters<typeof createSpaceMenu>[1]> = {}
) {
  const calls: [string, unknown][] = []
  const waiting: ((answer: Result<unknown>) => void)[] = []
  const opened: string[] = []
  const surface = {
    document,
    ready: true,
    store: { lost: false },
    externalOpened: false,
    request: (name: string, input: unknown) => {
      calls.push([name, input])
      return new Promise((resolve) => waiting.push(resolve as (answer: Result<unknown>) => void))
    },
    openExternal: (url: string) => {
      opened.push(url)
      return Promise.resolve({ opened: true })
    }
  }
  const quiet = document.createElement('h2')
  const made = createSpaceMenu(surface as unknown as Surface, { remove, rest: () => quiet.focus(), ...options })
  const menu = made.menu as unknown as FakeElement
  const question = made.question as unknown as FakeElement
  const failure = made.failure as unknown as FakeElement
  document.body.append(menu, question, failure, quiet)
  made.update(on)

  const [button, list] = menu.children as [FakeElement, FakeElement]
  const items = () =>
    list.children.map((item) => {
      const [label, note] = item.children as [FakeElement, FakeElement]
      return { node: item, label: label.textContent, off: item.getAttribute('aria-disabled') === 'true', note: note.textContent }
    })
  return {
    made,
    surface,
    calls,
    waiting,
    /** What was asked of the Space itself, leaving out the external viewer's address. */
    ran: () => calls.filter(([name]) => name === 'space.run').map(([, input]) => input),
    opened,
    menu,
    question,
    failure,
    quiet,
    button,
    list,
    items,
    labels: () => items().map((item) => item.label),
    /** Opens the menu if it is closed, and presses the item of this name. */
    choose(label: string) {
      if (list.hidden) button.click()
      const found = items().find((item) => item.label === label)
      assert.ok(found, `there is no item ${label}`)
      found.node.click()
    },
    /** The question's text, or null while none is asked. */
    asked: () => (question.hidden ? null : question.children[0]!.textContent),
    say(yes: boolean) {
      const buttons = question.children[1]!.children
      buttons[yes ? 1 : 0]!.click()
    },
    async answer(value: Result<unknown>) {
      waiting.shift()!(value)
      await settle()
    }
  }
}
