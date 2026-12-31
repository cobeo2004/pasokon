// Another computer comes on show under a focus on the old one's part. What is typed next must do
// nothing: the focus goes to the new one's name.

import assert from 'node:assert/strict'
import { setTimeout as sleep } from 'node:timers/promises'
import { check, control, count, LIVE, reads, sent, short } from './harness.mjs'
import { click, scenario } from './sidebar-steps.mjs'

const fixture = (name, input) => ({ fixture: { name, input } })
const remove = (spaceId) => fixture('space.run', { spaceId, op: 'delete' })
const toDocs = { file: '{"version":1,"spaceId":"docs"}' }
const focus = (page, selector) => page.evaluate(`document.querySelector('${selector}').focus()`)
const onName = (page, name) =>
  page.evaluate(`(() => { const n = document.activeElement; return n.matches('${name}') ? n.textContent : n.className })()`)

/** A space, letters and Enter, which must take no control and reach no computer. */
async function doNothing(page, name, computer) {
  assert.equal(await onName(page, name), computer, 'the focus is on the new name')
  await page.clearCalls()
  for (const step of [{ type: ' ' }, { type: 'more' }, { type: ' ' }, { type: 'text' }, { key: 'Enter' }]) {
    await page.act(step)
  }
  await sleep(600)
  const calls = await page.calls()
  assert.equal(count(calls, 'lease.take'), 0)
  assert.deepEqual(sent(calls).map(short), [])
  assert.deepEqual(calls.filter((call) => call.name.startsWith('clipboard.')), [])
  assert.deepEqual(page.orcaCalls, [], 'nothing opened')
  assert.equal(await page.evaluate(`document.querySelector('.pk-note:not([hidden])') !== null`), false, 'no note')
  assert.equal(await page.evaluate(`document.querySelectorAll('.pk-menu-list:not([hidden])').length`), 0, 'no menu')
}

/**
 * In the sidebar: `arrange` on `app`, then `change`, which puts `computer` on show. The focus goes to
 * its name, or to the heading `at` names.
 */
function sidebar(what, scenarioName, arrange, change, computer, at = ['.pk-heading', computer]) {
  check(`${what}: a space, letters and Enter then do nothing`, { scenario: scenarioName }, async (page) => {
    await page.waitFor(LIVE)
    await arrange(page)
    await page.act(change)
    await reads(page, '.pk-heading', computer)
    await sleep(600)
    await doNothing(page, ...at)
  })
}

const take = (page) => focus(page, '.pk-take')
const more = (page) => click(page, '.pk-actions-box', 'More')
const reset = async (page) => (await more(page), click(page, '.pk-menu-list', 'Reset…'))

sidebar('Take Control focused as the workspace is switched', 'agent-working', take, scenario('docs-focused'), 'docs')
sidebar('Take Control focused as its computer is deleted', 'another-asks', take, remove('app'), 'docs')
sidebar('More focused as the workspace is switched', 'agent-working', (page) => focus(page, '.pk-actions-box .pk-menu > button'), scenario('docs-focused'), 'docs')
sidebar('the More menu open as the workspace is switched', 'agent-working', more, scenario('docs-focused'), 'docs')
sidebar('a question More asked as the workspace is switched', 'agent-working', reset, scenario('docs-focused'), 'docs')
sidebar(
  'logs closing with their computer',
  'another-asks',
  async (page) => (await more(page), await click(page, '.pk-menu-list', 'Logs'), await sleep(300)),
  remove('app'),
  'docs',
  // The logs stood where the list of computers does.
  ['.pk-computers .pk-part-heading', 'Computers']
)

check('Hand Back focused as its computer is deleted: a space opens no note', { scenario: 'two-ask' }, async (page) => {
  await page.waitFor(LIVE)
  await page.act(remove('app'))
  await reads(page, '.pk-heading', 'Research bot')
  await focus(page, '.pk-hand-back')
  await page.act(remove('bot'))
  await reads(page, '.pk-heading', 'docs')
  await sleep(600)
  await doNothing(page, '.pk-heading', 'docs')
})

/** In the full tab: `arrange` on `app`, both computers held where `held`, then the file moves. */
function tab(what, held, arrange) {
  check(`full tab, ${what} as the file moves: a space, letters and Enter then do nothing`, { page: 'tab' }, async (page) => {
    await page.waitFor(LIVE)
    if (held) {
      await page.act(fixture('lease.take', { spaceId: 'docs' }))
      await control(page)
    }
    await arrange(page)
    await page.act(toDocs)
    await reads(page, '.pk-tab-name', 'docs')
    await sleep(600)
    await doNothing(page, '.pk-tab-name', 'docs')
  })
}

const menu = (label) => (page) => click(page, '.pk-tab-menus', label)

tab('Take Control focused', false, take)
tab('Hand Back focused', true, (page) => focus(page, '.pk-hand-back'))
tab('the Send keys menu open', true, menu('Send keys'))
tab('the Clipboard menu open', true, menu('Clipboard'))
tab('the More menu open', false, menu('More'))
tab('a question More asked', false, async (page) => (await menu('More')(page), click(page, '.pk-menu-list', 'Reset…')))

check('full tab, the strip’s words focused as the file moves to a paused computer: the focus goes to its name', { page: 'tab' }, async (page) => {
  await page.waitFor(LIVE)
  await page.act(fixture('space.run', { spaceId: 'docs', op: 'suspend' }))
  await sleep(600)
  await focus(page, '.pk-strip-text')
  await page.act(toDocs)
  await reads(page, '.pk-tab-name', 'docs')
  await sleep(600)
  await doNothing(page, '.pk-tab-name', 'docs')
})

// As before: the old computer's viewer is closed, which lets go of what it held, and the picture's
// blur forgets it here. Nothing of it goes to the new computer.
check('full tab: a key held as the file moves is let go with the old computer and sent to no other', { page: 'tab' }, async (page) => {
  await page.waitFor(LIVE)
  await page.act(fixture('lease.take', { spaceId: 'docs' }))
  await control(page)
  await page.act({ down: 'c' })
  await sleep(400)
  await page.clearCalls()
  await page.evaluate(`(window.blurs = 0, document.querySelector('.pk-canvas').addEventListener('blur', () => window.blurs++))`)
  await page.act(toDocs)
  await reads(page, '.pk-tab-name', 'docs')
  await page.waitFor(LIVE)
  await page.act({ up: 'c' })
  await sleep(600)
  const calls = await page.calls()
  assert.equal(await page.evaluate('window.blurs'), 1)
  assert.equal(count(calls, 'viewer.close'), 1)
  assert.deepEqual(sent(calls), [])
  assert.equal(await onName(page, '.pk-tab-name'), 'docs')
})
