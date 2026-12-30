// What the tab's checks ask of its page: the menus and their items, and a worker that answers as told.

import assert from 'node:assert/strict'
import { shown } from './harness.mjs'

export const WIDTHS = [1280, 700, 400, 320]
export const GROUPS = ['Clipboard', 'Send keys', 'More']
export const SEND = 'Send my clipboard to this computer'
export const COPY = "Copy this computer's clipboard to my Mac"
export const EXTERNAL = 'Open External Viewer'
export const LOST = 'Lost contact with pasokon. Trying again…'
const CTRL = ['ControlLeft', 'Control', 'control']
const ALT = ['AltLeft', 'Alt', 'alt']
const COMMAND = ['MetaLeft', 'Meta', 'meta']

export const line = (e) => `${e.code}${e.down ? '+' : '-'} ${e.key} [${e.mods}]`
/** The modifier down, the key down and up, the modifier up: what a chord is to arrive as. */
const chord = ([code, key, mod], other, name) => [
  `${code}+ ${key} [${mod}]`,
  `${other}+ ${name} [${mod}]`,
  `${other}- ${name} [${mod}]`,
  `${code}- ${key} []`
]
const letters = (held, prefix) => ['W', 'T', 'N', 'Q'].map((l) => [`${prefix}+${l}`, chord(held, `Key${l}`, l.toLowerCase())])
/** By scenario, the Send keys items and what each is to send. */
export const CHORDS = {
  'agent-working': [
    ...letters(CTRL, 'Ctrl'),
    ['Alt+Tab', chord(ALT, 'Tab', 'Tab')],
    ['Super', ['MetaLeft+ Meta [meta]', 'MetaLeft- Meta []']],
    ['Print Screen', ['PrintScreen+ PrintScreen []', 'PrintScreen- PrintScreen []']]
  ],
  'mac-guest': [...letters(COMMAND, 'Command'), ['Command+Tab', chord(COMMAND, 'Tab', 'Tab')]]
}

export const button = (label) =>
  `[...document.querySelectorAll('.pk-tab-bar .pk-menu > button')].find((n) => n.textContent === ${JSON.stringify(label)} && n.getClientRects().length)`
const ROWS = `[...document.querySelectorAll('.pk-menu-item')].filter((n) => n.getClientRects().length)`
export const row = (label) => `${ROWS}.find((n) => n.firstChild.textContent === ${JSON.stringify(label)})`
/** Each item on show as [label, its second line, whether it is disabled]. */
export const listed = (page) =>
  page.evaluate(`${ROWS}.map((n) => [n.firstChild.textContent, n.lastChild.hidden ? '' : n.lastChild.textContent, n.getAttribute('aria-disabled') === 'true'])`)
export const labels = async (page) => (await listed(page)).map(([label]) => label)

export async function press(page, expression) {
  const middle = await page.evaluate(`(() => {
    const node = ${expression}
    if (!node) return null
    node.scrollIntoView({ block: 'nearest' })
    const box = node.getBoundingClientRect()
    return [box.x + box.width / 2, box.y + box.height / 2]
  })()`)
  assert.ok(middle, `there is nothing to press: ${expression}`)
  await page.act({ click: middle })
}

/** Opens the menu of this name. */
export const open = (page, group) => press(page, button(group))
export async function choose(page, group, label) {
  await open(page, group)
  await press(page, row(label))
}

/** The open menu lies wholly inside the frame. */
export async function listInFrame(page, what) {
  const [left, top, right, bottom, width, height] = await page.evaluate(`(() => {
    const box = document.querySelector('.pk-tab-bar .pk-menu-list:not([hidden])').getBoundingClientRect()
    return [box.left, box.top, box.right, box.bottom, innerWidth, innerHeight]
  })()`)
  assert.ok(left >= 0 && top >= 0 && right <= width && bottom <= height, `${what}: ${[left, top, right, bottom]} in ${[width, height]}`)
}

/** Nothing on show reaches past a side of the frame. */
export async function nothingSticksOut(page, when) {
  const out = await page.evaluate(`[...document.querySelectorAll('body *')].filter((n) => {
    if (!n.getClientRects().length) return false
    const box = n.getBoundingClientRect()
    return box.left < -0.5 || box.right > innerWidth + 0.5
  }).map((n) => n.className || n.tagName)`)
  assert.deepEqual(out, [], when)
  await noScroll(page)
}

export const noScroll = async (page) =>
  assert.deepEqual(
    await page.evaluate(`[document.documentElement.scrollWidth - innerWidth, document.documentElement.scrollHeight - innerHeight]`),
    [0, 0],
    'the page does not scroll'
  )

export const questionShown = (page) => shown(page, '.pk-tab-question .pk-confirm')
export const openList = (page) => shown(page, '.pk-tab-bar .pk-menu-list:not([hidden])')
