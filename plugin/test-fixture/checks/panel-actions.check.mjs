// The sidebar panel's More menu, its questions, the external viewer and Open Full Tab.

import assert from 'node:assert/strict'
import { setTimeout as sleep } from 'node:timers/promises'
import { check, LIVE, textOf, shown, reads, focused, count, until } from './harness.mjs'

const LOST = 'Lost contact with pasokon. Trying again…'
const scenario = (name) => ({ fixture: { name: 'fixture.set', input: { name } } })
const row = (id) => `.pk-computer[data-id="${id}"]`
const ran = (calls) => calls.filter((call) => call.name === 'space.run').map((call) => call.input)
const openMenu = { click: '.pk-menu > button' }
/** Presses the menu item of this name. */
const choose = async (page, label) => {
  await page.act(openMenu)
  const found = await page.evaluate(`(() => {
    const item = [...document.querySelectorAll('.pk-menu-item')].find((n) => n.firstElementChild.textContent === ${JSON.stringify(label)})
    item?.click()
    return Boolean(item)
  })()`)
  assert.ok(found, `there is no item ${label}`)
  await sleep(100)
}
/** Makes the worker answer one request with a refusal; `null` puts it right. */
const refuse = (page, name, message) =>
  page.evaluate(`(() => {
    const plugin = window.orca.plugin
    plugin.real ??= plugin.request
    plugin.request = ${message === null} ? plugin.real : (name, input, options) =>
      name === ${JSON.stringify(name)}
        ? Promise.resolve({ ok: false, error: { code: 'backend_failed', message: ${JSON.stringify(message)} } })
        : plugin.real(name, input, options)
  })()`)

check('Suspend goes at once; Stop and Delete ask first, with focus on Cancel', {}, async (page) => {
  await page.waitFor(LIVE)
  await choose(page, 'Suspend')
  await reads(page, '.pk-meta', 'Docker · Paused')

  await choose(page, 'Stop…')
  assert.equal(await focused(page), 'Cancel')
  assert.match(await textOf(page, '.pk-shown .pk-actions-box .pk-confirm p'), /^Stop app\? /)
  await page.act({ key: 'Escape' })
  assert.equal(await focused(page), 'More')
  assert.equal(await shown(page, '.pk-actions-box .pk-confirm'), false)
  assert.equal(ran(await page.calls()).length, 1)

  await choose(page, 'Stop…')
  await page.act({ key: 'Tab' })
  await page.act({ key: 'Enter' })
  await reads(page, '.pk-meta', 'Docker · Off')

  await choose(page, 'Delete…')
  assert.equal(await focused(page), 'Cancel')
  assert.equal(await textOf(page, '.pk-actions-box .pk-confirm p'), 'Delete app? Its files are gone for good.')
  await page.act({ key: 'Tab' })
  await page.act({ key: 'Enter' })
  await until('the delete', async () => ran(await page.calls()).length === 3)
  assert.deepEqual(ran(await page.calls()), [
    { spaceId: 'app', op: 'suspend' },
    { spaceId: 'app', op: 'stop' },
    { spaceId: 'app', op: 'delete' }
  ])
})

check('a question about a Space that stops being shown is cancelled', {}, async (page) => {
  await page.waitFor(LIVE)
  await choose(page, 'Reset…')
  assert.equal(await shown(page, '.pk-actions-box .pk-confirm'), true)
  await page.act({ click: row('docs') })
  await reads(page, '.pk-heading', 'docs')
  assert.equal(await shown(page, '.pk-actions-box .pk-confirm'), false)
  assert.equal(ran(await page.calls()).length, 0)
})

check('a second question takes the first one\'s place, and goes with its Space too', {}, async (page) => {
  await page.waitFor(LIVE)
  await choose(page, 'Reset…')
  await choose(page, 'Delete…')
  assert.equal(await textOf(page, '.pk-actions-box .pk-confirm p'), 'Delete app? Its files are gone for good.')
  await page.act({ click: row('docs') })
  await reads(page, '.pk-heading', 'docs')
  assert.equal(await shown(page, '.pk-actions-box .pk-confirm'), false)
  assert.equal(ran(await page.calls()).length, 0)
})

check('a question is withdrawn once its action can no longer run', {}, async (page) => {
  await page.waitFor(LIVE)
  await choose(page, 'Reset…')
  await page.act(scenario('status-busy'))
  await reads(page, '.pk-meta', 'Docker · Starting…')
  assert.equal(await shown(page, '.pk-actions-box .pk-confirm'), false)
})

check('the external viewer is asked for as the menu opens, and opened by the press', {}, async (page) => {
  await page.waitFor(LIVE)
  assert.equal(count(await page.calls(), 'external.prepare'), 0)
  await page.act({ hold: 'external.prepare' })
  await page.act(openMenu)
  const first = `document.querySelector('.pk-menu-item')`
  assert.equal(await page.evaluate(`${first}.getAttribute('aria-disabled')`), 'true')
  assert.equal(await page.evaluate(`${first}.lastElementChild.textContent`), 'Preparing…')
  await page.act({ key: 'ArrowDown' })
  await page.act({ release: 'external.prepare' })
  await page.waitFor(`${first}.getAttribute('aria-disabled') === 'false'`)
  assert.equal(await page.evaluate(`${first}.lastElementChild.textContent`), 'Closes when you hand back. Open it again to watch.')
  assert.equal(count(await page.calls(), 'external.prepare'), 1)
  await page.act({ click: '.pk-menu-item' })
  assert.deepEqual(page.orcaCalls, [{ note: 'openExternal', detail: 'http://127.0.0.1:9/x/fixture/' }])
  await page.act(openMenu) // the link works once
  await until('a new address', async () => count(await page.calls(), 'external.prepare') === 2)
})

check('nothing is prepared for a computer that is not running', { scenario: 'status-stopped' }, async (page) => {
  await reads(page, '.pk-meta', 'Docker · Off')
  await page.act(openMenu)
  await sleep(200)
  assert.equal(count(await page.calls(), 'external.prepare'), 0)
})

check('Open Full Tab asks for the tab, and a refusal shows under it until the next press', {}, async (page) => {
  await page.waitFor(LIVE)
  await page.act({ click: '.pk-open-tab' })
  await until('the request', async () => count(await page.calls(), 'tab.open') === 1)
  assert.deepEqual((await page.calls()).find((call) => call.name === 'tab.open').input, { spaceId: 'app' })
  assert.equal(await textOf(page, '.pk-failure'), '')
  assert.equal(await page.evaluate(`document.querySelector('.pk-failure').getAttribute('aria-live')`), 'polite')

  await refuse(page, 'tab.open', 'Open a workspace on this computer first.')
  await page.act({ click: '.pk-open-tab' })
  await reads(page, '.pk-failure', 'Open a workspace on this computer first.')
  const [button, message] = await page.evaluate(`['.pk-open-tab', '.pk-failure'].map((s) => document.querySelector(s).getBoundingClientRect().top)`)
  assert.ok(message > button)
  await page.act(scenario('agent-working'))
  await sleep(300)
  assert.equal(await textOf(page, '.pk-failure'), 'Open a workspace on this computer first.', 'a Snapshot leaves it')
  await refuse(page, 'tab.open', null)
  await page.act({ click: '.pk-open-tab' })
  await reads(page, '.pk-failure', '')

  await refuse(page, 'space.run', 'Docker is not running.')
  await choose(page, 'Restart')
  await reads(page, '.pk-failure', 'Docker is not running.')
  await page.act({ click: row('docs') })
  await reads(page, '.pk-failure', '')
})

const act = (what) => ({ fixture: { name: 'fixture.act', input: { do: what } } })
const items = (page) =>
  page.evaluate(`[...document.querySelectorAll('.pk-menu-item')].map((n) =>
    [n.getAttribute('aria-disabled'), n.querySelector('small').textContent])`)

check('lost contact turns off Open Full Tab and every item, and withdraws a question', {}, async (page) => {
  await page.waitFor(LIVE)
  await choose(page, 'Delete…')
  await page.act(act('offline'))
  await reads(page, '.pk-overlay-text', LOST)
  assert.equal(await shown(page, '.pk-shown .pk-actions-box .pk-confirm'), false)
  assert.equal(await page.evaluate(`document.querySelector('.pk-open-tab').getAttribute('aria-disabled')`), 'true')
  await page.clearCalls()
  await page.act({ click: '.pk-open-tab' })
  await page.act(openMenu)
  assert.deepEqual([...new Set((await items(page)).map(String))], ['true,Lost contact'])
  const calls = await page.calls()
  assert.equal(count(calls, 'tab.open') + count(calls, 'external.prepare'), 0)
  // Rows only switch the view, so they still work.
  await page.act({ key: 'Escape' }) // the open menu lies over them
  await page.act({ click: row('docs') })
  await reads(page, '.pk-heading', 'docs')
  await page.act(act('online'))
  await page.waitFor(`document.querySelector('.pk-open-tab').getAttribute('aria-disabled') === 'false'`, { ms: 10_000 })
})

check('lost contact with no computer chosen says so, until it is back', { scenario: 'empty' }, async (page) => {
  await reads(page, '.pk-empty-text', 'app has no computer yet.')
  await page.act(act('offline'))
  await reads(page, '.pk-empty-text', LOST)
  await page.act(act('online'))
  await page.waitFor(`document.querySelector('.pk-empty-text').textContent === 'app has no computer yet.'`, { ms: 10_000 })
})

check('Show still works while contact is lost', { scenario: 'another-asks' }, async (page) => {
  await page.waitFor(LIVE)
  await page.act(act('offline'))
  await reads(page, '.pk-overlay-text', LOST)
  await page.act({ click: '.pk-needs button' })
  await reads(page, '.pk-heading', 'docs')
})

check('pausing the computer on show keeps it there, with its words and Resume, though another is running', { scenario: 'none-here' }, async (page) => {
  await page.waitFor(LIVE)
  await reads(page, '.pk-heading', 'docs')
  await choose(page, 'Suspend')
  await reads(page, '.pk-meta', 'Docker · Paused')
  assert.equal(await textOf(page, '.pk-heading'), 'docs')
  assert.match(await textOf(page, '.pk-overlay-text'), /Apps stay open and it still uses memory\.$/)
  await page.act({ click: '.pk-overlay .pk-button' })
  await page.waitFor(LIVE, { what: 'the picture back' })
  assert.equal(await textOf(page, '.pk-heading'), 'docs')
  assert.deepEqual(ran(await page.calls()).at(-1), { spaceId: 'docs', op: 'resume' })
})
