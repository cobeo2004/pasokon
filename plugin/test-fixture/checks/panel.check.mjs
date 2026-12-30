// The sidebar panel: what stands where, what a press does, and what a new Snapshot must not disturb.

import assert from 'node:assert/strict'
import { setTimeout as sleep } from 'node:timers/promises'
import { check, LIVE, textOf, shown, reads, focused, focusIsCanvas, count, until, control } from './harness.mjs'

const scenario = (name) => ({ fixture: { name: 'fixture.set', input: { name } } })
const row = (name) => `.pk-computer[data-id="${name}"]`
const ran = (calls) => calls.filter((call) => call.name === 'space.run').map((call) => call.input)
const current = (page) =>
  page.evaluate(`[...document.querySelectorAll('.pk-computer[aria-current="true"]')].map((n) => n.dataset.id)`)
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

check('Show brings the Space that needs you, and nothing switches by itself', { scenario: 'another-asks' }, async (page) => {
  await page.waitFor(LIVE)
  assert.equal(await textOf(page, '.pk-needs-text'), 'docs needs you')
  await sleep(2500) // past a heartbeat
  assert.equal(await textOf(page, '.pk-heading'), 'app')
  await page.act({ click: '.pk-needs button' })
  await reads(page, '.pk-heading', 'docs')
  await reads(page, '.pk-strip-text', 'Claude needs you')
  assert.equal(await shown(page, '.pk-needs'), false)
  assert.equal(await page.evaluate(`document.activeElement.classList.contains('pk-heading')`), true, 'focus goes to what was asked for')
  const opened = (await page.calls()).filter((call) => call.name === 'viewer.open').at(-1).input
  assert.deepEqual([opened.spaceId, opened.takeOver], ['docs', true])
})

check('with two asking, the row names the one that asked first, then the next', { scenario: 'two-ask' }, async (page) => {
  await page.waitFor(LIVE)
  assert.equal(await textOf(page, '.pk-needs-text'), 'docs needs you')
  await page.act({ click: '.pk-needs button' })
  await reads(page, '.pk-needs-text', 'Research bot needs you')
  assert.equal(await focused(page), 'Show', 'the button keeps the focus while there is another')
})

check('a press on a row shows that Space and marks it', { scenario: 'agent-working' }, async (page) => {
  await page.waitFor(LIVE)
  assert.deepEqual(await current(page), ['app'])
  await page.act({ click: row('bot') })
  await reads(page, '.pk-heading', 'Research bot')
  assert.deepEqual(await current(page), ['bot'])
  assert.equal(await page.evaluate(`document.activeElement.dataset.id`), 'bot')
})

check('Snapshots that change nothing rebuild nothing, and focus stays on a row', { scenario: 'agent-working' }, async (page) => {
  await page.waitFor(LIVE)
  await page.evaluate(`document.querySelector('${row('docs')}').focus()`)
  await page.evaluate(`(() => {
    window.mark = document.activeElement
    window.moved = 0
    new MutationObserver((records) => (window.moved += records.filter((r) => r.type === 'childList').length))
      .observe(document.querySelector('.pk-panel'), { subtree: true, childList: true })
  })()`)
  for (let i = 0; i < 3; i++) {
    await page.act(scenario('agent-working'))
    await sleep(250)
  }
  assert.equal(await page.evaluate(`document.activeElement === window.mark`), true)
  assert.equal(await page.evaluate('window.moved'), 0, 'nodes added or removed')
})

check('a row that moves to another group keeps the focus', { scenario: 'agent-working' }, async (page) => {
  await page.waitFor(LIVE)
  await page.evaluate(`document.querySelector('${row('docs')}').focus()`)
  // Focus moves to the docs workspace, so docs goes to the top group.
  await page.act(scenario('control-while-docs-asks'))
  await page.waitFor(`document.querySelector('.pk-group h3').textContent === 'This workspace'
    && document.querySelector('.pk-group .pk-computer').dataset.id === 'docs'`)
  assert.equal(await page.evaluate(`document.activeElement.dataset.id`), 'docs')
})

check('the open menu survives a Snapshot', { scenario: 'agent-working' }, async (page) => {
  await page.waitFor(LIVE)
  await page.act(openMenu)
  await page.act({ key: 'ArrowDown' })
  const before = await focused(page)
  await page.act(scenario('agent-working'))
  await sleep(300)
  assert.equal(await shown(page, '.pk-menu-list'), true)
  assert.equal(await focused(page), before)
})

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

check('while the person has control, a request elsewhere and a changed focus switch nothing', { scenario: 'human-in-control' }, async (page) => {
  await page.waitFor(LIVE)
  await reads(page, '.pk-heading', 'app')
  await page.act(scenario('control-while-docs-asks'))
  await reads(page, '.pk-needs-text', 'docs needs you')
  await sleep(300)
  assert.equal(await textOf(page, '.pk-heading'), 'app')
  assert.deepEqual(await current(page), ['app'])
})

for (const [name, title] of [['not-ready', "pasokon isn't ready yet"], ['checking', 'Checking…']]) {
  check(`while health is "${title}" the shown Space is hidden and the list stays`, { scenario: name }, async (page) => {
    await reads(page, '.pk-empty-text', title)
    assert.equal(await shown(page, '.pk-shown'), false)
    assert.equal(await shown(page, row('docs')), true)
  })
}

check('the first failed check is named, and the Space comes back when health does', { scenario: 'not-ready' }, async (page) => {
  await reads(page, '.pk-check-title', 'pasokon sidecar')
  assert.equal(await textOf(page, '.pk-check-detail'), 'The sidecar is not installed.')
  await page.act(scenario('agent-working'))
  await page.waitFor(LIVE, { ms: 10_000 })
  assert.equal(await shown(page, '.pk-shown'), true)
  assert.equal(await shown(page, '.pk-empty'), false)
})

for (const [name, text] of [
  ['empty', 'app has no computer yet.'],
  ['not-local', 'Computers work only with workspaces on this Mac.'],
  ['no-workspace', 'Open a workspace, or make a standalone computer.']
]) {
  check(`with no computer chosen, "${name}" says why, with nothing to press`, { scenario: name }, async (page) => {
    await reads(page, '.pk-empty-text', text)
    assert.equal(await shown(page, '.pk-shown'), false)
    assert.equal(await page.evaluate(`document.querySelectorAll('.pk-empty button').length`), 0)
  })
}

check('markup in the names of computers shows as text', { scenario: 'markup-in-names' }, async (page) => {
  await page.waitFor(LIVE)
  assert.equal(await textOf(page, '.pk-heading'), '<i>app</i>')
  assert.equal(await textOf(page, '.pk-needs-text'), '<b>docs</b> needs you')
  assert.equal(await textOf(page, `${row('app')} .pk-computer-name`), '<i>app</i>')
  assert.equal(await page.evaluate(`document.querySelectorAll('i, b, u, img').length`), 0)
})

check('markup in a check or a workspace name shows as text', { scenario: 'markup-in-checks' }, async (page) => {
  await reads(page, '.pk-check-title', '<b>Docker</b>')
  assert.equal(await textOf(page, '.pk-check-detail'), '<img src=x>')
  await page.act(scenario('markup-in-workspace'))
  await reads(page, '.pk-empty-text', '<u>ws</u> has no computer yet.')
  assert.equal(await page.evaluate(`document.querySelectorAll('i, b, u, img').length`), 0)
})

check('everything is reached by Tab, in the order it is seen', { scenario: 'another-asks' }, async (page) => {
  await page.waitFor(LIVE)
  const seen = []
  for (let i = 0; i < 7; i++) {
    await page.act({ key: 'Tab' })
    seen.push(
      await page.evaluate(`(() => { const n = document.activeElement
        return n.classList.contains('pk-canvas') ? 'canvas' : (n.dataset.id ?? n.textContent) })()`)
    )
  }
  assert.deepEqual(seen, ['Show', 'Take Control', 'canvas', 'Open Full Tab', 'More', 'app', 'docs'])
  assert.equal(await page.evaluate(`getComputedStyle(document.activeElement).outlineStyle`), 'solid', 'the focus can be seen')
  await page.act({ key: 'Enter' })
  await reads(page, '.pk-heading', 'docs')
})
