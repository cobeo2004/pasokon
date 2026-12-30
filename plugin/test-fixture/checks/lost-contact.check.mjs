// Lost contact with pasokon.

import assert from 'node:assert/strict'
import { setTimeout as sleep } from 'node:timers/promises'
import { check, YOURS, LIVE, textOf, reads, count, control } from './harness.mjs'

const LOST = 'Lost contact with pasokon. Trying again…'

const unpressable = (page, selector) =>
  page.evaluate(`document.querySelector('${selector}').getAttribute('aria-disabled') === 'true'`)

const OFFLINE = { fixture: { name: 'fixture.act', input: { do: 'offline' } } }
const ONLINE = { fixture: { name: 'fixture.act', input: { do: 'online' } } }

check('lost contact dims the picture and stops input', {}, async (page) => {
  await control(page)
  await page.act(OFFLINE)
  await reads(page, '.pk-overlay-text', LOST)
  await page.clearCalls()
  await page.act({ type: 'a' })
  await sleep(500)
  assert.equal(count(await page.calls(), 'viewer.input'), 0)
  await page.act(ONLINE)
  await page.waitFor(LIVE, { ms: 10_000 })
  assert.equal(await textOf(page, '.pk-strip-text'), YOURS)
})

check('while contact is lost Take Control cannot be pressed', {}, async (page) => {
  await page.waitFor(LIVE)
  await page.act(OFFLINE)
  await reads(page, '.pk-overlay-text', LOST)
  assert.equal(await unpressable(page, '.pk-take'), true)
  await page.clearCalls()
  await page.act({ click: '.pk-take' })
  assert.equal(count(await page.calls(), 'lease.take'), 0)
  await page.act(ONLINE)
  await page.waitFor(`document.querySelector('.pk-take').getAttribute('aria-disabled') === 'false'`, { ms: 10_000 })
})

check('while contact is lost Hand Back cannot be pressed, and the note stays', {}, async (page) => {
  await control(page)
  await page.act({ click: '.pk-hand-back' })
  await page.act({ type: 'kept' })
  await page.act(OFFLINE)
  await reads(page, '.pk-overlay-text', LOST)
  assert.equal(await unpressable(page, '.pk-hand-back'), true)
  assert.equal(await unpressable(page, '.pk-send'), true)
  await page.clearCalls()
  await page.act({ key: 'Meta+Enter' })
  await page.act({ click: '.pk-send' })
  assert.equal(count(await page.calls(), 'lease.handBack'), 0)
  assert.equal(await page.evaluate(`document.querySelector('.pk-note textarea').value`), 'kept')
  await page.act(ONLINE)
  await page.waitFor(`document.querySelector('.pk-send').getAttribute('aria-disabled') === 'false'`, { ms: 10_000 })
  assert.equal(await page.evaluate(`document.querySelector('.pk-note textarea').value`), 'kept')
})

check('lost contact withdraws the Stop question over the picture', { scenario: 'status-suspended-idle' }, async (page) => {
  const stop = '.pk-overlay .pk-actions .pk-button:nth-child(2)'
  const asked = `Boolean(document.querySelector('.pk-overlay .pk-confirm').getClientRects().length)`
  await reads(page, stop, 'Stop')
  await page.act({ click: stop })
  await page.waitFor(asked, { what: 'the question' })
  await page.act(OFFLINE)
  await reads(page, '.pk-overlay-text', LOST)
  assert.equal(await page.evaluate(asked), false)
  await page.act(ONLINE)
  await reads(page, stop, 'Stop')
  assert.equal(await page.evaluate(asked), false, 'and it does not come back')
  assert.equal(count(await page.calls(), 'space.run'), 0)
})
