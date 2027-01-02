// What the checks of the sidebar's own parts share. Each runs at the narrow and the wide end.

import { check } from './harness.mjs'

export const both = (name, options, run) => {
  for (const width of [280, 480]) check(`${name} (${width} px)`, { ...options, width }, run)
}

/** Requests that keep the picture going, which no button here sends. */
const STREAM = new Set(['state.get', 'viewer.open', 'viewer.heartbeat', 'viewer.input', 'viewer.setProfile', 'viewer.close', 'external.prepare'])

/** Every other request, as `[name, input]`. */
export const asked = async (page) =>
  (await page.calls()).filter((call) => !STREAM.has(call.name)).map((call) => [call.name, call.input])

export const act = (input) => ({ fixture: { name: 'fixture.act', input } })
export const refuse = (code, message = 'No.') => act({ do: 'refuse', code, message })

/** A selector for the nth button on show under `scope` that reads `label`. */
export async function button(page, scope, label, nth = 0) {
  const find = `[...document.querySelectorAll(${JSON.stringify(`${scope} button`)})]
    .filter((n) => n.textContent === ${JSON.stringify(label)} && n.getClientRects().length)[${nth}]`
  await page.waitFor(`Boolean(${find})`, { what: `a ${label} button in ${scope}` })
  await page.evaluate(`(() => {
    document.querySelector('[data-pick]')?.removeAttribute('data-pick');
    ${find}.setAttribute('data-pick', '')
  })()`)
  return '[data-pick]'
}

export const click = async (page, scope, label, nth) => page.act({ click: await button(page, scope, label, nth) })

export const isOff = async (page, scope, label, nth) =>
  page.evaluate(`document.querySelector('${await button(page, scope, label, nth)}').getAttribute('aria-disabled') === 'true'`)

/** What has the focus: its words, or else its id. */
export const active = (page) =>
  page.evaluate(`(() => { const n = document.activeElement; return n === document.body ? '' : n.textContent || n.id || n.tagName })()`)

export const onShow = (page, selector) =>
  page.evaluate(`[...document.querySelectorAll(${JSON.stringify(selector)})].filter((n) => n.getClientRects().length).map((n) => n.textContent)`)

/** More, then Logs, of the computer on show. */
export const openLogs = async (page) => {
  await page.act({ click: '.pk-menu > button' })
  await page.evaluate(`[...document.querySelectorAll('.pk-menu-item')].find((n) => n.firstElementChild.textContent === 'Logs').click()`)
  await page.waitFor(`document.querySelector('.pk-logs-box').textContent !== ''`, { what: 'the lines' })
}
