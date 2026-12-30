// The More menu and the confirmations, by keyboard.

import assert from 'node:assert/strict'
import { check, LIVE, textOf, shown, reads, focused, count, until } from './harness.mjs'

check('the menu and its confirmation work from the keyboard', { page: 'tab' }, async (page) => {
  await page.waitFor(LIVE)
  await page.evaluate(`document.querySelector('.pk-menu > button').focus()`)
  const item = async () => (await focused(page)).replace(/(Viewer|computer|…)(.*)$/, '$1')
  const keys = async (...names) => {
    for (const key of names) await page.act({ key })
  }
  await keys('ArrowDown')
  assert.equal(await item(), 'Open External Viewer')
  await keys('ArrowDown')
  assert.match(await focused(page), /^Send my clipboard.*Take control first$/)
  await keys('Enter') // disabled: nothing happens, and the reason stays readable
  assert.equal(await shown(page, '.pk-menu-list'), true)
  assert.equal(count(await page.calls(), 'clipboard.send'), 0)
  await keys('End')
  assert.equal(await item(), 'Stop…')
  await keys('Home')
  assert.equal(await item(), 'Open External Viewer')
  await keys('ArrowUp')
  assert.equal(await item(), 'Stop…')
  await keys('Escape')
  assert.equal(await shown(page, '.pk-menu-list'), false)
  assert.equal(await focused(page), 'More')

  await keys('ArrowUp', 'Enter')
  assert.equal(await shown(page, 'body > .pk-confirm'), true)
  assert.equal(await focused(page), 'Cancel')
  await keys('Escape')
  assert.equal(await shown(page, 'body > .pk-confirm'), false)
  assert.equal(await focused(page), 'More')
  assert.equal(count(await page.calls(), 'space.run'), 0)

  await keys('ArrowUp', 'Enter', 'Tab')
  assert.equal(await focused(page), 'Stop')
  await keys('Enter')
  await until('the stop', async () => count(await page.calls(), 'space.run') === 1)

  await page.act({ click: '.pk-menu > button' })
  assert.equal(await shown(page, '.pk-menu-list'), true)
  await page.act({ click: '.fx-name' })
  assert.equal(await shown(page, '.pk-menu-list'), false)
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
