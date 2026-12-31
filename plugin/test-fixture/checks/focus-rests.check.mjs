// Where the focus comes to rest when a list closes or a form goes: a place that is on show, and on a
// button only where the person's own press asks for it.

import assert from 'node:assert/strict'
import { setTimeout as sleep } from 'node:timers/promises'
import { check, LIVE, reads, shown } from './harness.mjs'
import { active, click, refuse, scenario } from './sidebar-steps.mjs'

/** The New computer form filled in, and Create pressed. */
async function create(page) {
  await page.waitFor(LIVE)
  await click(page, '.pk-new', 'New computer')
  await page.act({ type: 'Scratch' })
  await click(page, '.pk-new', 'Create')
}

check('Close in the No room list goes back into the refused New computer form, on another computer too', {}, async (page) => {
  await page.act(refuse('not_enough_memory', 'Short of memory.'))
  await create(page)
  await page.waitFor(`document.activeElement.closest('.pk-room') !== null`, { what: 'the list to open' })
  await page.act(scenario('docs-focused'))
  await reads(page, '.pk-heading', 'docs')
  await click(page, '.pk-room', 'Close')
  await sleep(600)
  assert.equal(await shown(page, '.pk-room'), false)
  assert.equal(await active(page), 'Create')
  assert.equal(await page.evaluate(`document.activeElement.closest('.pk-new') !== null`), true)
})
