// A list of checks and their fixes: Setup in place of the shown Space while pasokon is not ready, and
// the list the row at the foot opens once it is.

import type { CheckId, Result, Snapshot } from '../../../protocol.ts'
import { el, setChildren, setText } from '../../view/elements/el.ts'
import type { Surface } from '../../view/surface/surface.ts'
import { answered } from '../controls/answered.ts'
import { keepingFocus } from '../controls/focus.ts'
import { pressButton, turnOff } from '../controls/press-button.ts'
import { createCheckRow } from './check-row.ts'
import { setupModel, type SetupInput, type SetupModel } from './setup-model.ts'

/** How long a button reads "Copied". */
const COPIED_MS = 4_000

export function createSetup(
  surface: Surface,
  {
    say,
    model = setupModel,
    fallback,
    onGone,
    class: name = 'pk-part pk-setup'
  }: {
    say: (text: string) => void
    /** What is listed, or null when nothing is. */
    model?: (input: SetupInput) => SetupModel | null
    /** Takes the focus of a button that has gone, where there is no heading to take it. */
    fallback?: HTMLElement
    /** It had the focus, and it has gone. */
    onGone?: () => void
    class?: string
  }
) {
  const view = surface.document.defaultView!
  const heading = el('h2', { class: 'pk-part-heading', tabIndex: -1 })
  const list = el('ul', { class: 'pk-checks' })
  const again = pressButton('Check again', { target: () => 'recheck', run: () => void recheck() })
  const againRefused = el('p', { class: 'pk-error pk-refused' })
  const element = el(
    'section',
    { class: name, hidden: true },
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
  /** The Snapshot last seen while not settling: what a settling page is drawn from. */
  let settled: Snapshot | null = null

  function forget(): void {
    for (const timer of copied.values()) view.clearTimeout(timer)
    copied.clear()
    refused.clear()
    rows.clear()
    list.replaceChildren()
    recheckRefused = null
  }

  function input(): SetupInput {
    const { snapshot, lost } = surface.store
    const { settling } = surface
    if (!settling) settled = snapshot
    // Settling, the list keeps its rows and words, and every button is off, as with contact lost.
    return { snapshot: settled, lost: settling || lost, running, copied: new Set(copied.keys()), refused, rechecking, recheckRefused }
  }

  /** Sends one request for a row or the foot, and says why if it was refused. */
  async function send(answer: Promise<Result<unknown>>, keep: (message: string) => void): Promise<boolean> {
    const result = await answered(answer)
    if (result.ok) return true
    // Unless the list has gone meanwhile, with nothing left to say it under.
    if (model(input())) {
      keep(result.error.message)
      say(result.error.message)
    }
    return false
  }

  async function copy(check: CheckId): Promise<void> {
    refused.delete(check)
    view.clearTimeout(copied.get(check))
    copied.delete(check)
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
    const shown = model(input())
    const had = !element.hidden && element.contains(surface.document.activeElement)
    keepingFocus(element, fallback ?? heading, () => {
      element.hidden = !shown
      if (!shown) return forget()
      heading.hidden = !shown.heading
      setText(heading, shown.heading)
      setChildren(
        list,
        shown.rows.map((next) => {
          const found = row(next.id)
          found.update(next)
          return found.element
        })
      )
      const listed = new Set(shown.rows.map((next) => next.id))
      for (const id of rows.keys()) if (!listed.has(id)) rows.delete(id)
      turnOff(again, shown.recheck.disabled)
      againRefused.hidden = !shown.recheck.refused
      setText(againRefused, shown.recheck.refused ?? '')
    })
    if (had && !shown) onGone?.()
  }

  return {
    element,
    update,
    /** Puts the focus on its heading. */
    focus(): void {
      heading.focus()
    }
  }
}
