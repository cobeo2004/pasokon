// A secret field on a fake page: its clock, what it says aloud and the saved values it asks for,
// which a test answers by hand. Every value a test uses here is made up.

import { createSecretFields, type SecretField, type SecretOptions } from '../panel/credentials/secret-field.ts'
import { fakeClock, settle } from './fake-clock.ts'
import type { FakeElement, fakeDocument } from './fake-dom.ts'
import { press } from './fake-surface.ts'

export function secretRig(document: ReturnType<typeof fakeDocument>) {
  const clock = fakeClock()
  const cancels = new Map<number, () => void>()
  let timers = 0
  document.defaultView.setTimeout = ((run: () => void, ms: number) => {
    cancels.set(++timers, clock.setTimer(run, ms))
    return timers
  }) as typeof document.defaultView.setTimeout
  document.defaultView.clearTimeout = ((timer: number) => cancels.get(timer)?.()) as typeof document.defaultView.clearTimeout

  const said: string[] = []
  const reads: ((value: string | null | Promise<never>) => void)[] = []
  const fields = createSecretFields({ document: document as unknown as Document, say: (text) => said.push(text) })

  function add(over: Partial<SecretOptions> = {}) {
    const field = fields.field({
      id: 'pk-password',
      label: 'Password',
      what: () => 'password',
      reveal: () => new Promise<string | null>((resolve) => reads.push(resolve)),
      ...over
    })
    const element = field.element as unknown as FakeElement
    document.body.append(element)
    return { field, element, ...parts(element) }
  }

  /** The field's input is replaced now and then, so it is looked for each time. */
  function parts(element: FakeElement) {
    const buttons = element.all((node) => node.tagName === 'button')
    return {
      input: () => element.all((node) => node.tagName === 'input')[0]!,
      /** Show, Showing… or Hide. */
      eye: buttons[0]!,
      /** Remove or Undo. */
      other: buttons[1]!,
      problem: () => element.all((node) => node.className.includes('pk-field-error') && !node.hidden)[0]?.textContent ?? ''
    }
  }

  return {
    fields,
    said,
    reads,
    clock,
    add,
    press,
    type(input: FakeElement, text: string): void {
      input.value = text
      input.dispatch('input')
    },
    paste(input: FakeElement, text: string) {
      return input.dispatch('paste', { clipboardData: { getData: () => text } })
    },
    /** Answers the oldest read still waiting. */
    async answer(value: string | null | Promise<never>): Promise<void> {
      reads.shift()!(value)
      await settle()
    }
  }
}

export type SecretRig = ReturnType<typeof secretRig>
export type SecretOnPage = ReturnType<SecretRig['add']>
export type { SecretField }
