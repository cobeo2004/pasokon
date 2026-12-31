// Where the focus comes to rest when a list closes or a form goes: a place that is on show, and on a
// button only where the person's own press asks for it.

import assert from 'node:assert/strict'
import { setTimeout as sleep } from 'node:timers/promises'
import { check, LIVE, reads, shown } from './harness.mjs'
import { act, active, asked, click, refuse, scenario } from './sidebar-steps.mjs'

const fixture = (name, input) => ({ fixture: { name, input } })
const notReady = act({ do: 'health', like: 'not-ready' })
const onSetup = (page) => page.evaluate(`document.activeElement.matches('.pk-setup .pk-part-heading')`)

/** A space and Enter, which must send nothing. */
async function doNothing(page) {
  await page.clearCalls()
  await page.act({ type: ' ' })
  await page.act({ key: 'Enter' })
  await sleep(600)
  assert.deepEqual(await asked(page), [])
}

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

check('a No room list closing by itself while pasokon is not ready leaves the focus on Setup’s heading', {}, async (page) => {
  await page.waitFor(LIVE)
  await page.act(refuse('not_enough_memory', 'Short of memory.'))
  await click(page, '.pk-actions-box', 'More')
  await click(page, '.pk-menu-list', 'Restart')
  await page.waitFor(`document.activeElement.closest('.pk-room') !== null`, { what: 'the list to open' })
  await page.act(notReady)
  await sleep(3000)
  await page.act(fixture('space.run', { spaceId: 'app', op: 'delete' }))
  await page.waitFor(`document.querySelector('.pk-room').hidden`, { what: 'the list to close' })
  await sleep(600)
  assert.equal(await onSetup(page), true)
  await doNothing(page)
})

// With one computer running, so that there is room for the new one.
check('Create answered after pasokon stopped being ready leaves the focus on Setup’s heading', { scenario: 'status-running' }, async (page) => {
  await page.act({ hold: 'space.create' })
  await create(page)
  await page.act(notReady)
  await sleep(3200)
  await page.act({ release: 'space.create' })
  await sleep(600)
  assert.equal(await shown(page, '.pk-new form'), false)
  assert.equal(await onSetup(page), true)
  await doNothing(page)
})
