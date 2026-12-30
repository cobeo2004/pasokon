// A new computer never takes the picture off one the person controls, in a real page.

import assert from 'node:assert/strict'
import { setTimeout as sleep } from 'node:timers/promises'
import { control, count, reads, until } from './harness.mjs'
import { both, click } from './sidebar-steps.mjs'

/** The viewer that the next key of this code went to. */
const typedTo = async (page, key, code) => {
  await page.act({ click: '.pk-canvas' })
  await page.act({ key })
  return until(`${code} to be sent`, async () =>
    (await page.calls()).find((call) => call.name === 'viewer.input' && call.input.events.some((e) => e.code === code))?.input.viewerId
  )
}

both('a computer made while in control is said, and the picture and the keys stay', { scenario: 'status-running' }, async (page) => {
  await control(page)
  const first = await typedTo(page, 'a', 'KeyA')

  await click(page, '.pk-new', 'New computer')
  await page.waitFor(`document.activeElement.id === 'pk-new-name'`, { what: 'focus on Name' })
  await page.act({ type: 'Scratch' })
  await click(page, '.pk-form', 'Create')
  await reads(page, '.pk-news', 'Scratch is ready to show.')
  await sleep(500)

  assert.equal(await typedTo(page, 'b', 'KeyB'), first)
  assert.equal(count(await page.calls(), 'viewer.open'), 0)
  assert.equal(count(await page.calls(), 'viewer.close'), 0)
  await reads(page, '.pk-heading', 'app')
})
