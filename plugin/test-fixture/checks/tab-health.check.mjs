// What the full tab says over its picture while health is not `ok`, at every width.

import assert from 'node:assert/strict'
import { setTimeout as sleep } from 'node:timers/promises'
import { at, check, control, count, LIVE, picture, reads, shown, textOf, YOURS } from './harness.mjs'
import { LOST, nothingSticksOut, press, WIDTHS } from './tab-page.mjs'

const BLOCKED = "pasokon isn't ready yet"
const FIX = 'Open pasokon in the sidebar to fix it.'
/** The scenario, what the box says, and the line under it. */
const STATES = [
  ['not-ready', BLOCKED, FIX],
  ['checking', 'Checking…', null]
]

const fixture = (page, name, input) => page.act({ fixture: { name, input } })
const boxed = (page) =>
  page.evaluate(`(() => {
    const overlay = document.querySelector('.pk-screen .pk-overlay')
    const detail = overlay.querySelector('.pk-overlay-detail')
    return {
      text: overlay.querySelector('.pk-overlay-text').textContent,
      detail: detail.getClientRects().length ? detail.textContent : null,
      buttons: [...overlay.querySelectorAll('button')].filter((n) => n.getClientRects().length).map((n) => n.textContent)
    }
  })()`)

/** Neither a hint, a click nor Enter offers or takes control. */
async function takesNothing(page) {
  const middle = at(await picture(page), 0.5, 0.25)
  await page.act({ hover: middle })
  assert.equal(await page.evaluate(`getComputedStyle(document.querySelector('.pk-hint')).opacity`), '0', 'no hint to click')
  await page.act({ click: middle })
  await page.evaluate(`document.querySelector('.pk-canvas').focus()`)
  await page.act({ key: 'Enter' })
  await sleep(300)
  assert.equal(count(await page.calls(), 'lease.take'), 0)
  assert.equal(await page.evaluate(`document.querySelector('.pk-canvas').getAttribute('aria-label')`), 'Desktop')
}

for (const width of WIDTHS) {
  for (const [scenario, text, detail] of STATES) {
    check(`health "${scenario}" is said over the picture, with no buttons (${width})`, { page: 'tab', width, scenario }, async (page) => {
      await reads(page, '.pk-overlay-text', text)
      assert.deepEqual(await boxed(page), { text, detail, buttons: [] })
      await reads(page, '.pk-tab-name', 'app')
      await nothingSticksOut(page, scenario)
      await takesNothing(page)
    })
  }

  check(`health that goes while the picture is live covers it, and the picture comes back (${width})`, { page: 'tab', width }, async (page) => {
    await page.waitFor(LIVE)
    await fixture(page, 'fixture.set', { name: 'not-ready' })
    await reads(page, '.pk-overlay-text', BLOCKED)
    await takesNothing(page)
    await fixture(page, 'fixture.set', { name: 'agent-working' })
    await page.waitFor(LIVE)
  })

  check(`Hand Back still works while pasokon is not ready (${width})`, { page: 'tab', width, scenario: 'not-ready-in-control' }, async (page) => {
    await reads(page, '.pk-overlay-text', BLOCKED)
    await reads(page, '.pk-strip-text', YOURS)
    await press(page, `document.querySelector('.pk-hand-back')`)
    await press(page, `document.querySelector('.pk-send')`)
    await page.waitFor(`document.querySelector('.pk-strip-text').textContent !== ${JSON.stringify(YOURS)}`)
    assert.equal(count(await page.calls(), 'lease.handBack'), 1)
    assert.equal(await textOf(page, '.pk-overlay-text'), BLOCKED)
  })
}

check('lost contact is said before health', { page: 'tab', scenario: 'not-ready' }, async (page) => {
  await reads(page, '.pk-overlay-text', BLOCKED)
  await fixture(page, 'fixture.act', { do: 'offline' })
  await reads(page, '.pk-overlay-text', LOST)
  assert.equal(await shown(page, '.pk-overlay-detail'), false)
})

check("the picture's Stop question is withdrawn when pasokon stops being ready", { page: 'tab', scenario: 'status-suspended-idle' }, async (page) => {
  await page.waitFor(`[...document.querySelectorAll('.pk-overlay button')].some((n) => n.textContent === 'Stop')`)
  await press(page, `[...document.querySelectorAll('.pk-overlay button')].find((n) => n.textContent === 'Stop')`)
  assert.equal(await shown(page, '.pk-overlay .pk-confirm'), true)
  await fixture(page, 'fixture.set', { name: 'not-ready-suspended' })
  await reads(page, '.pk-overlay-text', BLOCKED)
  assert.deepEqual((await boxed(page)).buttons, [])
  assert.equal(count(await page.calls(), 'space.run'), 0)
})

check('with control held and pasokon not ready, the mouse stops at the box', { page: 'tab' }, async (page) => {
  await control(page)
  await fixture(page, 'fixture.set', { name: 'not-ready-in-control' })
  await reads(page, '.pk-overlay-text', BLOCKED)
  await page.clearCalls()
  await page.act({ click: at(await picture(page), 0.1, 0.1) })
  await sleep(300)
  assert.equal(count(await page.calls(), 'viewer.input'), 0)
})
