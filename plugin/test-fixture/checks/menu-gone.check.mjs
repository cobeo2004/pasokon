// A focused menu item that goes away, or a whole menu, must not hand the focus to another button: a
// space there would run it.

import assert from 'node:assert/strict'
import { setTimeout as sleep } from 'node:timers/promises'
import { check, LIVE, scenario } from './harness.mjs'
import { asked, click } from './sidebar-steps.mjs'

const run = (op) => ({ fixture: { name: 'space.run', input: { spaceId: 'app', op } } })
const onList = (page) => page.evaluate(`document.activeElement.matches('.pk-menu-list:not([hidden])')`)
const label = (page) => page.evaluate(`document.activeElement.firstChild?.textContent ?? document.activeElement.className`)

/** Moves down the open menu to the item of this name, by the keyboard. */
async function arrowTo(page, name) {
  for (let i = 0; i < 10 && (await label(page)) !== name; i++) await page.act({ key: 'ArrowDown' })
  assert.equal(await label(page), name)
}

/** `from` focused in More, the computer changed elsewhere, then a space and Enter, which do nothing. */
async function goes(page, from, op) {
  await arrowTo(page, from)
  await page.act(run(op))
  await sleep(600)
  assert.equal(await onList(page), true, `${from} has gone: the focus is on the menu`)
  assert.equal(await page.evaluate('getComputedStyle(document.activeElement).outlineStyle'), 'solid', 'and it shows')
  await page.clearCalls()
  await page.act({ type: ' ' })
  await page.act({ key: 'Enter' })
  await sleep(600)
  assert.deepEqual(await asked(page), [], `a space after ${from} went`)
  assert.equal(await onList(page), true)
}

const PAGES = { sidebar: [{}, '.pk-actions-box'], 'full tab': [{ page: 'tab' }, '.pk-tab-menus'] }

for (const [where, [options, menus]] of Object.entries(PAGES)) {
  check(`${where}: Suspend or Resume going from under the focus leaves it on the menu`, options, async (page) => {
    await page.waitFor(LIVE)
    await click(page, menus, 'More')
    await goes(page, 'Suspend', 'suspend')
    await page.act({ key: 'ArrowDown' })
    assert.equal(await label(page), await page.evaluate(`document.querySelector('.pk-menu-list:not([hidden])').firstChild.firstChild.textContent`))
    await goes(page, 'Resume', 'resume')
    await page.act({ key: 'ArrowUp' })
    assert.equal(await label(page), await page.evaluate(`document.querySelector('.pk-menu-list:not([hidden])').lastChild.firstChild.textContent`))
    await page.act({ key: 'Escape' })
    assert.equal(await page.evaluate('document.activeElement.textContent'), 'More')
  })
}

check('full tab: a menu with nothing left to list closes onto the computer’s name', { page: 'tab' }, async (page) => {
  await page.waitFor(LIVE)
  await click(page, '.pk-tab-menus', 'Clipboard')
  await page.act(scenario('no-extras'))
  await sleep(600)
  assert.equal(await page.evaluate(`document.activeElement.matches('.pk-tab-name')`), true, 'on the name')
  await page.clearCalls()
  await page.act({ type: ' ' })
  await page.act({ key: 'Enter' })
  await sleep(600)
  assert.deepEqual(await asked(page), [])
  assert.equal(await page.evaluate(`document.querySelectorAll('.pk-menu-list:not([hidden])').length`), 0)
})
