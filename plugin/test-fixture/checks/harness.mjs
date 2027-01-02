// The checks' list, and what more than one area needs to drive a page.

import { setTimeout as sleep } from 'node:timers/promises'

export const checks = []
export const check = (name, options, run) => checks.push({ name, options, run })
export const YOURS = "You're in control"

/** A picture on show with nothing over it. */
export const LIVE = `document.querySelector('.pk-screen:not([hidden])') !== null && document.querySelector('.pk-overlay').hidden`
export const HELD = `document.activeElement.classList.contains('pk-canvas') && !document.querySelector('.pk-leave').hidden`

export const textOf = (page, selector) => page.evaluate(`document.querySelector('${selector}')?.textContent ?? null`)
export const shown = (page, selector) => page.evaluate(`Boolean(document.querySelector('${selector}')?.getClientRects().length)`)

export const reads = (page, selector, text) =>
  page.waitFor(`document.querySelector('${selector}')?.textContent === ${JSON.stringify(text)}`, {
    ms: 8000,
    what: `${selector} to read ${text}`
  })

export const focused = (page) =>
  page.evaluate(`(() => { const n = document.activeElement; return n === document.body ? '' : n.textContent || n.tagName })()`)

export const focusIsCanvas = (page) => page.evaluate(`document.activeElement.classList.contains('pk-canvas')`)
export const count = (calls, name) => calls.filter((call) => call.name === name).length

/** Every input event sent, with the epoch it went under. */
export const sent = (calls) =>
  calls.filter((call) => call.name === 'viewer.input').flatMap((call) => call.input.events.map((e) => ({ ...e, epoch: call.input.epoch })))

export const short = (e) => (e.kind === 'key' ? `${e.code}${e.down ? '+' : '-'}` : e.kind === 'button' ? `${e.button}${e.down ? '+' : '-'}` : e.kind)

export const LOST = 'Lost contact with pasokon. Trying again…'
export const scenario = (name) => ({ fixture: { name: 'fixture.set', input: { name } } })
export const fixture = (name, input) => ({ fixture: { name, input } })
/** Only pasokon's health changes, to that scenario's: the lease and the viewer stay. */
export const health = (page, like) => page.act({ fixture: { name: 'fixture.act', input: { do: 'health', like } } })
export const openMenu = { click: '.pk-menu > button' }
export const one = (selector) => `document.querySelector('${selector}')`
export const overPicture = (label) => `[...document.querySelectorAll('.pk-overlay button')].find((b) => b.textContent === '${label}')`
export const went = async (page) => sent(await page.calls()).map(short)

export async function until(what, probe, ms = 5000) {
  for (const end = Date.now() + ms; ; await sleep(40)) {
    const found = await probe()
    if (found) return found
    if (Date.now() > end) throw new Error(`Gave up waiting for ${what}.`)
  }
}

/** Where `object-fit: contain` draws the picture, worked out here and not by the code under test. */
export const picture = (page) =>
  page.evaluate(`(() => {
    const canvas = document.querySelector('.pk-canvas')
    const box = canvas.getBoundingClientRect()
    const scale = Math.min(box.width / canvas.width, box.height / canvas.height)
    const width = canvas.width * scale
    const height = canvas.height * scale
    return { left: box.x + (box.width - width) / 2, top: box.y + (box.height - height) / 2, width, height, box: { left: box.x, width: box.width } }
  })()`)

export const at = (rect, x, y) => [rect.left + rect.width * x, rect.top + rect.height * y]

export async function control(page) {
  await page.waitFor(LIVE, { what: 'a picture' })
  await page.act({ click: '.pk-take' })
  await page.waitFor(HELD, { what: 'control' })
  await page.clearCalls()
}
