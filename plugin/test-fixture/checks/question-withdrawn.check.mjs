// A question withdrawn by itself must not hand the focus to what asked it: that button may do
// something else by now, and a space there would do it.

import assert from 'node:assert/strict'
import { setTimeout as sleep } from 'node:timers/promises'
import { check, LIVE, reads, scenario } from './harness.mjs'
import { active, asked, click } from './sidebar-steps.mjs'

const run = (op) => ({ fixture: { name: 'space.run', input: { spaceId: 'app', op } } })

/** A space and Enter, which must send nothing and open nothing. */
async function doNothing(page) {
  await page.clearCalls()
  await page.act({ type: ' ' })
  await page.act({ key: 'Enter' })
  await sleep(600)
  assert.deepEqual(await asked(page), [])
  assert.equal(await page.evaluate(`document.querySelectorAll('.pk-menu-list:not([hidden]), .pk-confirm:not([hidden])').length`), 0)
}

/** With the question's Cancel focused, `change` withdraws it. */
async function withdrawn(page, change, name) {
  assert.equal(await active(page), 'Cancel')
  await page.act(change)
  await sleep(700)
  assert.equal(await page.evaluate(`document.activeElement.matches('${name}')`), true, `on ${name}`)
  await doNothing(page)
}

const PAGES = {
  sidebar: [{}, '.pk-actions-box', '.pk-heading'],
  'full tab': [{ page: 'tab' }, '.pk-tab-menus', '.pk-tab-name']
}

for (const [where, [options, menus, name]] of Object.entries(PAGES)) {
  check(`${where}: More’s question, withdrawn by itself, leaves the focus on the computer’s name`, options, async (page) => {
    await page.waitFor(LIVE)
    await click(page, menus, 'More')
    await click(page, '.pk-menu-list', 'Reset…')
    await withdrawn(page, scenario('no-extras'), name)
  })

  check(`${where}: the picture’s Stop question, withdrawn by itself, leaves the focus on the computer’s name`, { ...options, scenario: 'suspended' }, async (page) => {
    await click(page, '.pk-overlay', 'Stop')
    await withdrawn(page, run('resume'), name)
  })
}

check('a No room Stop that turns into Suspend under its question leaves the focus on the list’s heading', { scenario: 'limit-no-suspend' }, async (page) => {
  await reads(page, '.pk-heading', 'app')
  await click(page, '.pk-overlay', 'Start')
  await click(page, '.pk-room-row[data-id="docs"]', 'Stop…')
  await withdrawn(page, scenario('limit-reached'), '.pk-room .pk-part-heading')
})
