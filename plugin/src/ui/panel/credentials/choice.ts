// A group of radios. While it is off they stay where the focus can be, and do not change.

import { el } from '../../view/elements/el.ts'

export type Option = readonly [value: string, label: string, hint?: string]

export function createChoice(name: string, legend: string, onChoose: (value: string) => void = () => {}) {
  const list = el('div', null)
  const element = el('fieldset', { class: 'pk-where' }, el('legend', null, legend), list)
  let radios: { value: string; radio: HTMLInputElement; row: HTMLElement }[] = []
  let chosen = ''
  let busy = false

  function choose(value: string): void {
    chosen = value
    for (const found of radios) found.radio.checked = found.value === value
  }

  function make([value, label, hint]: Option) {
    const radio = el('input', { type: 'radio', name, id: `${name}-${value}`, value })
    radio.addEventListener('click', (event) => busy && event.preventDefault())
    radio.addEventListener('change', () => {
      if (busy) return choose(chosen)
      choose(value)
      onChoose(value)
    })
    const help = hint ? el('p', { class: 'pk-muted', id: `${radio.id}-hint` }, hint) : null
    if (help) radio.setAttribute('aria-describedby', help.id)
    return { value, radio, row: el('div', null, el('label', { class: 'pk-radio' }, radio, label), help) }
  }

  return {
    element,
    choose,
    get value(): string {
      return chosen
    },
    set(options: readonly Option[], selected: string): void {
      radios = options.map(make)
      list.replaceChildren(...radios.map((found) => found.row))
      choose(selected)
    },
    /** Takes one out of the choice, or puts it back. */
    offer(value: string, on: boolean): void {
      for (const found of radios) if (found.value === value) found.row.hidden = !on
    },
    off(on: boolean): void {
      busy = on
      for (const { radio } of radios) {
        if (on) radio.setAttribute('aria-disabled', 'true')
        else radio.removeAttribute('aria-disabled')
      }
    }
  }
}
