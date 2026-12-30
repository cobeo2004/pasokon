// The tab's file moves to another computer, or stops naming one: typing does not follow it.

import assert from 'node:assert/strict'
import { setTimeout as sleep } from 'node:timers/promises'
import { at, check, control, count, focusIsCanvas, LIVE, picture, reads, sent, short, until } from './harness.mjs'

const naming = (spaceId) => JSON.stringify({ version: 1, spaceId })

/** Typing and Enter reach no computer, and take control of none. */
async function reachesNothing(page) {
  await page.clearCalls()
  await page.act({ type: 'secret' })
  await page.act({ key: 'Enter' })
  await sleep(300)
  const calls = await page.calls()
  assert.equal(count(calls, 'viewer.input') + count(calls, 'lease.take'), 0)
}

check('the file moves to another computer the person controls: the picture loses the focus', { page: 'tab' }, async (page) => {
  await page.waitFor(LIVE)
  await page.act({ fixture: { name: 'lease.take', input: { spaceId: 'docs' } } })
  await control(page)
  await page.act({ down: 'c' })
  await page.act({ file: naming('docs') })
  await reads(page, '.pk-tab-name', 'docs')
  await page.waitFor(LIVE)
  await sleep(300)
  assert.equal(await focusIsCanvas(page), false)
  await page.act({ up: 'c' })
  await reachesNothing(page)
  // A press on the picture gives it the focus again, and typing goes there.
  await page.act({ click: at(await picture(page), 0.5, 0.5) })
  await page.act({ key: 'a' })
  await until('the typing', async () => sent(await page.calls()).map(short).includes('KeyA+'))
})

check('the file stops naming a computer: the picture loses the focus, and does not take it back', { page: 'tab' }, async (page) => {
  await control(page)
  await page.act({ file: 'not a computer' })
  await page.waitFor(`document.querySelector('.pk-tab-nothing').getClientRects().length > 0`)
  assert.equal(await focusIsCanvas(page), false)
  await reachesNothing(page)
  await page.act({ file: naming('app') })
  await page.waitFor(LIVE)
  await sleep(300)
  assert.equal(await focusIsCanvas(page), false)
  await reachesNothing(page)
})
