// Setup, in place of the shown Space while pasokon is not ready: the checks and their fixes.

import type { CheckId, Result } from '../../../protocol.ts'
import { el, setChildren, setText } from '../../view/elements/el.ts'
import type { Surface } from '../../view/surface.ts'
import { answered } from '../controls/answered.ts'
import { keepingFocus } from '../controls/focus.ts'
import { pressButton, turnOff } from '../controls/press-button.ts'
import { createCheckRow } from './check-row.ts'
import { setupModel } from './setup-model.ts'

/** How long a button reads "Copied". */
const COPIED_MS = 4_000

export function createSetup(surface: Surface, { say }: { say: (text: string) => void }) {
  const view = surface.document.defaultView!
  const heading = el('h2', { class: 'pk-part-heading', tabIndex: -1 })
  const list = el('ul', { class: 'pk-checks' })
  const again = pressButton('Check again', { target: () => 'recheck', run: () => void recheck() })
  const againRefused = el('p', { class: 'pk-error pk-refused' })
  const element = el(
    'section',
    { class: 'pk-part pk-setup', hidden: true },
    heading,
    list,
    el('div', { class: 'pk-foot' }, again, againRefused)
  )

  const rows = new Map<CheckId, ReturnType<typeof createCheckRow>>()
  const running = new Set<CheckId>()
  /** The timer that turns "Copied" back, for each check just copied. */
  const copied = new Map<CheckId, number>()
  const refused = new Map<CheckId, string>()
  let rechecking = false
  let recheckRefused: string | null = null

  function forget(): void {
    for (const timer of copied.values()) view.clearTimeout(timer)
    copied.clear()
    refused.clear()
    rows.clear()
    list.replaceChildren()
    recheckRefused = null
  }

  /** Sends one request for a row or the foot, and says why if it was refused. */
  async function send(answer: Promise<Result<unknown>>, keep: (message: string) => void): Promise<boolean> {
    const result = await answered(answer)
    if (result.ok) return true
    // Health has come good meanwhile: there is nothing left to say it under.
    if (surface.store.snapshot?.health.state !== 'ok') {
      keep(result.error.message)
      say(result.error.message)
    }
    return false
  }

  async function copy(check: CheckId): Promise<void> {
    refused.delete(check)
    update()
    const ok = await send(surface.request('setup.copyCommand', { check }), (why) => refused.set(check, why))
    if (ok) {
      view.clearTimeout(copied.get(check))
      copied.set(check, view.setTimeout(() => (copied.delete(check), update()), COPIED_MS))
      say('Copied')
    }
    update()
  }

  async function run(check: CheckId): Promise<void> {
    refused.delete(check)
    running.add(check)
    update()
    await send(surface.request('setup.run', { check }), (why) => refused.set(check, why))
    running.delete(check)
    update()
  }

  async function recheck(): Promise<void> {
    recheckRefused = null
    rechecking = true
    update()
    await send(surface.request('setup.recheck'), (why) => (recheckRefused = why))
    rechecking = false
    update()
  }

  function row(check: CheckId) {
    let found = rows.get(check)
    if (!found) {
      found = createCheckRow(check, { copy: () => void copy(check), run: () => void run(check) })
      rows.set(check, found)
    }
    return found
  }

  function update(): void {
    const { snapshot, lost } = surface.store
    const model = setupModel({
      snapshot,
      lost,
      running,
      copied: new Set(copied.keys()),
      refused,
      rechecking,
      recheckRefused
    })
    keepingFocus(element, heading, () => {
      element.hidden = !model
      if (!model) return forget()
      setText(heading, model.heading)
      setChildren(
        list,
        model.rows.map((next) => {
          const found = row(next.id)
          found.update(next)
          return found.element
        })
      )
      const listed = new Set(model.rows.map((next) => next.id))
      for (const id of rows.keys()) if (!listed.has(id)) rows.delete(id)
      turnOff(again, model.recheck.disabled)
      againRefused.hidden = !model.recheck.refused
      setText(againRefused, model.recheck.refused ?? '')
    })
  }

  return { element, update }
}
