// The 3 s after pasokon stops being ready. A restart of its service goes by without Setup taking the
// sidebar and without the picture losing the keys; anything longer is shown as before.

import assert from 'node:assert/strict'
import { setTimeout as sleep } from 'node:timers/promises'
import { check, control, count, focused, focusIsCanvas, HELD, reads, sent, short, shown, until } from './harness.mjs'

const CHECKING = 'Checking…'
const NOT_READY = "pasokon isn't ready yet"
const SETUP_UP = `document.querySelector('.pk-setup')?.getClientRects().length > 0`

/** Only pasokon's health changes, to that scenario's: the lease and the viewer stay. */
const health = (page, like) => page.act({ fixture: { name: 'fixture.act', input: { do: 'health', like } } })
const went = async (page) => sent(await page.calls()).map(short)

/** Keeps everything the picture and Setup show from here, however briefly. */
const watch = (page) =>
  page.evaluate(`(() => {
    window.setupSeen = false
    window.said = []
    window.firstPicture = document.querySelector('.pk-canvas')
    new MutationObserver(() => {
      if (${SETUP_UP}) window.setupSeen = true
      const overlay = document.querySelector('.pk-overlay')
      if (!overlay.hidden) window.said.push(document.querySelector('.pk-overlay-text').textContent)
    }).observe(document.body, { subtree: true, attributes: true, childList: true, characterData: true })
  })()`)

for (const surface of ['panel', 'tab']) {
  check(`the service restarts within 3 s: typing goes on in the same picture, and nothing gives way (${surface})`, { page: surface }, async (page) => {
    await control(page)
    await watch(page)
    await health(page, 'not-ready')
    await reads(page, '.pk-overlay-text', CHECKING)
    assert.equal(await page.evaluate(`document.querySelector('.pk-view').classList.contains('pk-view--dim')`), true)
    assert.equal(await shown(page, '.pk-overlay .pk-button'), false)
    await sleep(600)
    await health(page, 'checking')
    await sleep(600)
    assert.equal(await focusIsCanvas(page), true)
    await page.clearCalls()
    await health(page, 'agent-working')
    await page.waitFor(HELD, { what: 'control again' })
    await page.act({ key: 'a' })
    await until('the typing', async () => (await went(page)).length >= 2)
    assert.deepEqual(await went(page), ['KeyA+', 'KeyA-'])
    assert.equal(count(await page.calls(), 'lease.take'), 0)
    await sleep(3200)
    assert.equal(await page.evaluate('window.setupSeen'), false)
    assert.equal(await page.evaluate(`window.said.includes(${JSON.stringify(NOT_READY)})`), false)
    assert.equal(await page.evaluate(`window.firstPicture === document.querySelector('.pk-canvas')`), true)
  })
}

check('pasokon still not ready after 3 s: a held key went at once, then Setup takes the sidebar', { page: 'panel' }, async (page) => {
  await control(page)
  await page.act({ down: 'c' })
  await until('the press to go', async () => (await went(page)).includes('KeyC+'))
  await health(page, 'not-ready')
  await until('the release', async () => (await went(page)).includes('KeyC-'), 1500)
  assert.equal(await shown(page, '.pk-setup'), false)
  await page.act({ up: 'c' })
  await page.waitFor(SETUP_UP, { ms: 8000, what: 'Setup' })
  assert.equal(await focused(page), '')
})

check('pasokon still not ready after 3 s: the tab’s picture then says so', { page: 'tab' }, async (page) => {
  await control(page)
  await health(page, 'not-ready')
  await reads(page, '.pk-overlay-text', CHECKING)
  const began = Date.now()
  await reads(page, '.pk-overlay-text', NOT_READY)
  assert.ok(Date.now() - began > 1500, 'not before the 3 s')
})
