// The rows of test settings, each a name and a value. Only the row that began with a saved name has
// that value saved, and only while it has that name.

import { el, setText } from '../../view/elements/el.ts'
import { pressButton, turnOff } from '../controls/press-button.ts'
import type { FormErrors, Setting } from './form-model.ts'
import type { createSecretFields, SecretField } from './secret-field.ts'
import { createTextField } from './text-field.ts'

const ONLY_TEST_VALUES =
  'Use test or staging values only. A program on the computer can read them. Values shorter than 6 characters are not hidden in output.'

type Row = {
  /** The saved name it began with, or null for one that was added. */
  origin: string | null
  name: ReturnType<typeof createTextField>
  value: SecretField
  remove: HTMLButtonElement
  group: HTMLElement
}

export function createSettingsRows(
  secrets: ReturnType<typeof createSecretFields>,
  /** Reads the saved value of this name, or null. */
  reveal: (name: string) => Promise<string | null>
) {
  const list = el('div', { class: 'pk-settings' })
  const add = pressButton('Add setting', { target: () => 'add', run: () => push(null).name.input.focus() })
  const problem = el('p', { class: 'pk-error pk-field-error', id: 'pk-cred-settings-error', hidden: true })
  const element = el('div', { class: 'pk-fields' }, el('p', { class: 'pk-muted' }, ONLY_TEST_VALUES), list, add, problem)
  let rows: Row[] = []
  /** For ids, which a row keeps when one above it goes. */
  let made = 0
  let lost = false
  let busy = false
  let shut = false

  function names(): void {
    rows.forEach((row, i) => {
      row.group.setAttribute('aria-label', `Setting ${i + 1}`)
      row.remove.setAttribute('aria-label', `Remove ${row.name.value.trim() || 'setting'}`)
    })
  }

  function off(row: Row): void {
    row.name.readOnly(busy)
    row.value.off(lost, busy, shut)
    turnOff(row.remove, lost || busy)
  }

  function push(origin: string | null): Row {
    const n = ++made
    const name = createTextField({ id: `pk-cred-setting-${n}-name`, label: 'Name' })
    name.set(origin ?? '')
    const value = secrets.field({
      id: `pk-cred-setting-${n}-value`,
      label: 'Value',
      what: () => (name.value.trim() ? `value of ${name.value.trim()}` : 'value'),
      reveal: () => (origin === null ? Promise.resolve(null) : reveal(origin))
    })
    const remove = pressButton('Remove', { target: () => String(n), run: () => take(row) })
    const group = el('div', { class: 'pk-setting', role: 'group' }, name.element, value.element, remove)
    const row: Row = { origin, name, value, remove, group }
    name.input.addEventListener('input', () => {
      value.setSaved(origin !== null && name.value.trim() === origin)
      names()
    })
    rows.push(row)
    list.append(group)
    value.open(origin !== null)
    off(row)
    names()
    return row
  }

  function drop(row: Row): void {
    row.value.dispose()
    row.group.remove()
  }

  function take(row: Row): void {
    const at = rows.indexOf(row)
    drop(row)
    rows.splice(at, 1)
    names()
    const next = rows[at] ?? rows[at - 1]
    if (next) next.name.input.focus()
    else add.focus()
  }

  return {
    element,
    /** The saved names, or null for a new credential, which begins with one empty row. */
    open(saved: readonly string[] | null): void {
      rows.forEach(drop)
      rows = []
      if (saved) saved.forEach(push)
      else push(null)
    },
    values: (): Setting[] => rows.map((row) => ({ name: row.name.value, value: row.value.state(), added: row.origin === null })),
    /** The new and changed values, by name. */
    typed: (): [string, string][] =>
      rows.flatMap((row) => (row.value.typed() === '' ? [] : [[row.name.value.trim(), row.value.typed()] as [string, string]])),
    clearSecrets(): void {
      for (const row of rows) row.value.open(row.origin !== null)
    },
    wrong(found: FormErrors['rows'], group: string | undefined): void {
      rows.forEach((row, i) => {
        row.name.wrong(found?.[i]?.name)
        row.value.wrong(found?.[i]?.value)
      })
      problem.hidden = !group
      setText(problem, group ?? '')
    },
    focus(key: 'add' | `name-${number}` | `value-${number}`): void {
      if (key === 'add') return add.focus()
      const [which, i] = key.split('-')
      const row = rows[Number(i)]
      if (which === 'name') row?.name.input.focus()
      else row?.value.focus()
    },
    off(noContact: boolean, saving: boolean, noStore: boolean): void {
      lost = noContact
      busy = saving
      shut = noStore
      rows.forEach(off)
      turnOff(add, lost || busy)
    }
  }
}
