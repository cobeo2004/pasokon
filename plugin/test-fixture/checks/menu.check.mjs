// The menus and the confirmations, by keyboard.

import assert from 'node:assert/strict'
import { check, LIVE, textOf, shown, reads, focused, count, until } from './harness.mjs'

const button = (label) => `[...document.querySelectorAll('.pk-tab-bar .pk-menu > button')].find((n) => n.textContent === '${label}')`
const OPEN = '.pk-tab-bar .pk-menu-list:not([hidden])'
const QUESTION = '.pk-tab-question .pk-confirm'

check('the menus and the confirmation work from the keyboard', { page: 'tab' }, async (page) => {
  await page.waitFor(LIVE)
  const at = (label) => page.evaluate(`${button(label)}.focus()`)
  const item = async () => (await focused(page)).replace(/(Viewer|computer|…)(.*)$/, '$1')
  const keys = async (...names) => {
    for (const key of names) await page.act({ key })
  }
  await at('More')
  await keys('ArrowDown')
  assert.equal(await item(), 'Open External Viewer')
  await keys('ArrowDown')
  assert.equal(await item(), 'Restart')
  await keys('End')
  assert.equal(await item(), 'Reset…')
  await keys('Home')
  assert.equal(await item(), 'Open External Viewer')
  await keys('ArrowUp')
  assert.equal(await item(), 'Reset…')
  await keys('Escape')
  assert.equal(await shown(page, OPEN), false)
  assert.equal(await focused(page), 'More')

  await at('Clipboard')
  await keys('ArrowDown')
  assert.match(await focused(page), /^Send my clipboard.*Take control first$/)
  await keys('Enter') // disabled: nothing happens, and the reason stays readable
  assert.equal(await shown(page, OPEN), true)
  assert.equal(count(await page.calls(), 'clipboard.send'), 0)
  await keys('Escape')
  assert.equal(await focused(page), 'Clipboard')

  await at('More')
  await keys('ArrowUp', 'ArrowUp', 'Enter')
  assert.equal(await shown(page, QUESTION), true)
  assert.equal(await focused(page), 'Cancel')
  await keys('Escape')
  assert.equal(await shown(page, QUESTION), false)
  assert.equal(await focused(page), 'More')
  assert.equal(count(await page.calls(), 'space.run'), 0)

  await keys('ArrowUp', 'ArrowUp', 'Enter', 'Tab')
  assert.equal(await focused(page), 'Stop')
  await keys('Enter')
  await until('the stop', async () => count(await page.calls(), 'space.run') === 1)
  assert.deepEqual((await page.calls()).find((call) => call.name === 'space.run').input, { spaceId: 'app', op: 'stop' })

  await page.act({ click: '.pk-tab-menus .pk-menu:last-child > button' })
  assert.equal(await shown(page, OPEN), true)
  await page.act({ click: '.pk-tab-name' })
  assert.equal(await shown(page, OPEN), false)
})

check('Stop over a suspended picture asks first', { scenario: 'suspended' }, async (page) => {
  const stop = '.pk-overlay .pk-actions .pk-button:nth-child(2)'
  await reads(page, stop, 'Stop')
  await page.act({ click: stop })
  assert.equal(await focused(page), 'Cancel')
  assert.match(await textOf(page, '.pk-overlay .pk-confirm p'), /^Stop app\? .*unsaved work is lost\.$/)
  await page.act({ key: 'Escape' })
  assert.equal(await focused(page), 'Stop')
  assert.equal(count(await page.calls(), 'space.run'), 0)
  await page.act({ key: 'Enter' })
  await page.act({ key: 'Tab' })
  await page.act({ key: 'Enter' })
  await reads(page, '.pk-overlay-text', 'This computer is off. Its files are kept.')
  assert.deepEqual((await page.calls()).find((call) => call.name === 'space.run').input, { spaceId: 'app', op: 'stop' })
})
