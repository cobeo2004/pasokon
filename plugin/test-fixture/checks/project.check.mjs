// A computer's project on both surfaces, from a first sync to a narrow frame of long names.
import assert from 'node:assert/strict'
import { setTimeout as sleep } from 'node:timers/promises'
import { check, focused, LIVE, reads } from './harness.mjs'
import { act, button, click, onShow } from './sidebar-steps.mjs'
import { choose, GROUPS, listed, listInFrame, nothingSticksOut, open, press, row } from './tab-page.mjs'

const panel = (name, scenario, run, width = 280) => check(`project: ${name} (panel)`, { page: 'panel', width, scenario }, run)
const tab = (name, scenario, run, width = 1280) => check(`project: ${name} (tab, ${width})`, { page: 'tab', width, scenario, file: '{"version":1,"spaceId":"app"}' }, run)

/** Long enough for a button that has just appeared to take a press. */
const later = () => sleep(600)
const dismiss = 'Dismiss: The project setup failed.'
const SECTION = '.pk-project'
const ACTIONS = '.pk-project-actions button'
const IN_CONTROL = "You're in control: hand back first."
const ran = async (page) => (await page.calls()).filter((call) => call.name === 'project.run').map(({ input }) => [input.op, input.workspaceId])
const slow = (stepMs) => act({ do: 'job', stepMs })
/** A Snapshot with nothing new, which ends the wait of an answered request. */
const again = act({ do: 'health', like: 'agent-working' })
const at = (label) => `[...document.querySelectorAll('${ACTIONS}')].find((n) => n.textContent === ${JSON.stringify(label)} && n.getClientRects().length)`
const appears = (page, label) => page.waitFor(`Boolean(${at(label)})`, { ms: 8000, what: `a ${label} button` })
const starts = (page, selector, text) => page.waitFor(`document.querySelector('${selector}')?.textContent.startsWith(${JSON.stringify(text)})`, { ms: 8000, what: `${selector} to start ${text}` })

/** The section is on show with its buttons old enough, and the calls so far are forgotten. */
async function ready(page, stepMs) {
  await page.waitFor(`document.querySelector('${SECTION}')?.getClientRects().length > 0`, { what: 'the section' })
  await later()
  if (stepMs) await page.act(slow(stepMs))
  await page.clearCalls()
}
const enterOn = (page, label) => page.evaluate(`${at(label)}.focus()`).then(() => page.act({ key: 'Enter' }))

panel('a sync goes from not synced to synced, and two presses before anything is back send one request', 'project-new', async (page) => {
  await ready(page, 300)
  await reads(page, '.pk-project-synced', 'Not synced yet')
  await page.act({ hold: 'project.run' })
  const sync = await button(page, SECTION, 'Sync app')
  await page.act({ click: sync })
  await page.act({ click: sync })
  await page.act({ release: 'project.run' })
  await reads(page, '.pk-project-doing', 'Copying 206 of 412 files…')
  await starts(page, '.pk-project-synced', 'Synced app ')
  assert.deepEqual(await onShow(page, ACTIONS), ['Sync app again', 'Run setup'])
  assert.deepEqual(await ran(page), [['sync', 'ws-app']])
})

panel('Enter twice on Sync does not cancel, and Cancel by keyboard leaves the focus on the heading', 'project-synced', async (page) => {
  await ready(page, 5000)
  await enterOn(page, 'Sync app again')
  await appears(page, 'Cancel')
  assert.equal(await focused(page), 'Project')
  await page.act({ key: 'Enter' })
  await page.act(again)
  await later()
  assert.deepEqual(await ran(page), [['sync', 'ws-app']])
  await page.act({ key: 'Tab' })
  assert.equal(await focused(page), 'Cancel')
  await page.act({ key: 'Enter' })
  await appears(page, 'Sync app again')
  assert.equal(await focused(page), 'Project')
  assert.deepEqual(await ran(page), [['sync', 'ws-app'], ['cancel', null]])
  // A job that ends by itself takes Cancel from under the focus.
  await page.act(slow(700))
  await page.act(again)
  await later()
  await enterOn(page, 'Sync app again')
  await appears(page, 'Cancel')
  await page.act({ key: 'Tab' })
  await appears(page, 'Sync app again')
  assert.equal(await focused(page), 'Project')
})

panel('a real double-click on Sync or on Cancel does nothing more, and a later single Cancel works', 'project-synced', async (page) => {
  await ready(page, 5000)
  // One click, the Snapshot with what it did, then the second click at the same point. What starts
  // or ends moves the buttons by a line, so the point is near the edge that both buttons cover.
  async function twice(label, other, y) {
    const point = await page.evaluate(`(() => { const box = ${at(label)}.getBoundingClientRect(); return [box.x + 20, ${y}] })()`)
    await page.act({ click: point })
    await appears(page, other)
    await page.act(again)
    await page.waitFor(`${at(other)}.getAttribute('aria-disabled') === 'false'`, { what: `${other} to be on` })
    assert.equal(await page.evaluate(`document.elementFromPoint(${point}) === ${at(other)}`), true, `${other} is under the pointer`)
    await page.act({ clickagain: point })
    await later()
  }
  await twice('Sync app again', 'Cancel', 'box.bottom - 4')
  assert.deepEqual(await ran(page), [['sync', 'ws-app']])
  await twice('Cancel', 'Sync app again', 'box.top + 4') // its first click is the single Cancel
  assert.deepEqual(await ran(page), [['sync', 'ws-app'], ['cancel', null]])
})

panel('the question by keyboard starts on Cancel, Escape keeps and Replace sends', 'project-other-workspace', async (page) => {
  await ready(page, 5000)
  await enterOn(page, 'Sync docs')
  await reads(page, '.pk-project .pk-confirm p', 'Replace app with docs on Build box? Everything in /workspace there is removed.')
  assert.equal(await focused(page), 'Cancel')
  await page.act({ key: 'Escape' })
  assert.equal(await focused(page), 'Sync docs')
  await later()
  await page.act({ key: 'Enter' })
  await later()
  await page.act({ key: 'Tab' })
  assert.equal(await focused(page), 'Replace')
  await page.act({ key: 'Enter' })
  await appears(page, 'Cancel')
  assert.equal(await focused(page), 'Project')
  assert.deepEqual(await ran(page), [['sync', 'ws-docs']])
})

panel('Take Control during a copy cancels it and says why', 'project-synced', async (page) => {
  await ready(page, 5000)
  await click(page, SECTION, 'Sync app again')
  await appears(page, 'Cancel')
  await page.act({ click: '.pk-take' })
  await reads(page, '.pk-project-failure .pk-error', IN_CONTROL)
  await reads(page, '.pk-project-reason', 'Hand back first')
  await reads(page, '.pk-news', IN_CONTROL)
})

panel('a failure: its details, the output, Close back to Show output, and Dismiss', 'project-failed', async (page) => {
  await ready(page)
  assert.equal((await onShow(page, '.pk-project-details li')).length, 5)
  await reads(page, '.pk-project-failure .pk-muted', 'and 2 more')
  await click(page, SECTION, 'Show output')
  await reads(page, '#pk-logs-title', 'Output on app')
  await starts(page, '.pk-logs-box', '$ npm run setup')
  await click(page, '.pk-logs', 'Close')
  assert.equal(await focused(page), 'Show output')
  await click(page, SECTION, 'Dismiss')
  await page.waitFor(`document.querySelector('.pk-project-failure').hidden`, { what: 'the failure to go' })
  assert.equal(await focused(page), 'Project')
})

panel('the port: a wrong number and a blocked one, then on and off with the focus following', 'project-ready', async (page) => {
  await ready(page)
  assert.equal(await page.evaluate(`document.querySelector('#pk-port').value`), '5173')
  const enter = async (text) => {
    await page.evaluate(`(() => { const field = document.querySelector('#pk-port'); field.focus(); field.select() })()`)
    await page.act({ type: text })
    await page.act({ key: 'Enter' })
  }
  await enter('80')
  await reads(page, '.pk-port-error', 'Enter a number from 1024 to 49151.')
  assert.equal(await page.evaluate(`document.activeElement.id`), 'pk-port')
  await enter('6768')
  await reads(page, '.pk-port-error', 'That port is in use or not allowed.')
  await enter('5173')
  await reads(page, '.pk-port-line', 'This computer can open localhost:5173 on your Mac.')
  assert.equal(await focused(page), 'Stop allowing')
  await page.act(again)
  await later()
  await page.act({ key: 'Enter' })
  await page.waitFor(`document.activeElement.id === 'pk-port'`, { what: 'the focus in the field' })
})

panel('what the project says is text, and nothing scrolls sideways at 240 px', 'project-markup', async (page) => {
  await ready(page)
  assert.equal(await page.evaluate(`document.querySelectorAll('${SECTION} :is(a, b, i, u, img, script)').length`), 0)
  assert.equal(await page.evaluate(`window.injected ?? null`), null)
  const text = await page.evaluate(`document.querySelector('${SECTION}').textContent`)
  for (const part of ['<img src=x', '<script>', '<u>preview.port</u>', '<a href=', '<i>old</i>']) assert.ok(text.includes(part), part)
  /** How far the page scrolls, and what sticks out of it. The long names and address are on show. */
  const sideways = () =>
    page.evaluate(`[document.documentElement.scrollWidth - innerWidth, ...[...document.querySelectorAll('.pk-panel *')]
      .filter((n) => n.getClientRects().length && n.getBoundingClientRect().right > innerWidth + 0.5).map((n) => n.className || n.tagName)]`)
  assert.deepEqual(await sideways(), [0])
  await page.act({ click: ACTIONS })
  assert.equal((await onShow(page, '.pk-project .pk-confirm')).length, 1)
  assert.deepEqual(await sideways(), [0])
}, 240)

tab('the menu syncs from not synced to synced', 'project-new', async (page) => {
  await page.waitFor(LIVE)
  await open(page, 'Project')
  assert.deepEqual(await listed(page), [['Sync app', 'Not synced yet', false]])
  await page.act(slow(1500))
  await press(page, row('Sync app'))
  await page.act(again)
  await open(page, 'Project')
  assert.deepEqual(await listed(page), [['Cancel', 'Checking what changed…', false]])
  await page.waitFor(`Boolean(${row('Sync app again')})`, { ms: 8000, what: 'the sync to end' })
  assert.match((await listed(page))[0][1], /^Synced app .*, 412 files$/)
})

tab('Cancel from the menu ends the job and says nothing', 'project-synced', async (page) => {
  await page.waitFor(LIVE)
  await page.act(slow(5000))
  await page.clearCalls()
  await choose(page, 'Project', 'Sync app again')
  await page.act(again)
  await choose(page, 'Project', 'Cancel')
  await open(page, 'Project')
  await page.waitFor(`Boolean(${row('Sync app again')})`, { what: 'the job to end' })
  assert.equal(await page.evaluate(`document.querySelector('.pk-tab-message').textContent`), '')
  assert.deepEqual(await ran(page), [['sync', 'ws-app'], ['cancel', null]])
})

tab('the question lies over the picture, one at a time with More’s, and the picture is inert', 'project-other-workspace', async (page) => {
  await page.waitFor(LIVE)
  await page.clearCalls()
  const asked = () => onShow(page, '.pk-tab-question .pk-confirm p')
  /** Where the focus is, and whether the picture is out of reach. */
  const held = async () => [await focused(page), await page.evaluate(`document.querySelector('.pk-screen').inert`)]
  await choose(page, 'Project', 'Sync docs')
  assert.match((await asked()).join(), /^Replace app with docs/)
  assert.deepEqual(await held(), ['Cancel', true])
  await page.act({ key: 'Escape' })
  assert.deepEqual(await held(), ['Project', false])
  await choose(page, 'More', 'Reset…')
  await choose(page, 'Project', 'Sync docs')
  assert.deepEqual([(await asked()).length, await held()], [1, ['Cancel', true]])
  await page.act({ key: 'Tab' })
  await page.act({ key: 'Enter' })
  await page.waitFor(`!document.querySelector('.pk-screen').inert`, { what: 'the picture to be reachable' })
  assert.deepEqual([await ran(page), await asked()], [[['sync', 'ws-docs']], []])
})

tab('Take Control during a copy cancels it and says why', 'project-synced', async (page) => {
  await page.waitFor(LIVE)
  await page.act(slow(5000))
  await choose(page, 'Project', 'Sync app again')
  await page.act({ click: '.pk-take' })
  await reads(page, '.pk-tab-message', IN_CONTROL)
  await page.act(again)
  await open(page, 'Project')
  const items = await listed(page)
  assert.deepEqual(items[0].slice(1), ['Hand back first', true])
  assert.equal(items.at(-1)[0], `Dismiss: ${IN_CONTROL}`)
})

tab('a failure is dismissed from the menu', 'project-failed', async (page) => {
  await page.waitFor(LIVE)
  await open(page, 'Project')
  assert.deepEqual((await listed(page)).at(-1), [dismiss, 'Open pasokon in the sidebar to see the output.', false])
  await press(page, row(dismiss))
  await open(page, 'Project')
  await page.waitFor(`!${row(dismiss)}`, { what: 'the failure to go' })
})

tab('what the project says is text, and the menu lies inside a 320 px tab', 'project-markup', async (page) => {
  await page.waitFor(LIVE)
  await nothingSticksOut(page, 'with the menu closed')
  await open(page, 'Project')
  await listInFrame(page, 'the Project menu')
  assert.equal(await page.evaluate(`((list) => list.scrollWidth - list.clientWidth)(document.querySelector('.pk-menu-list:not([hidden])'))`), 0)
  assert.equal(await page.evaluate(`document.querySelectorAll('.pk-menu-list :is(a, b, i, u, img, script)').length`), 0)
  assert.ok((await listed(page)).some(([label]) => label.includes('<img src=x')))
}, 320)

for (const width of [280, 320, 480, 520]) {
  tab('each of the four menus lies inside the frame', 'project-ready', async (page) => {
    await page.waitFor(LIVE)
    for (const group of ['Project', ...GROUPS]) {
      await open(page, group)
      await listInFrame(page, `${group} at ${width}`)
      await page.act({ key: 'Escape' })
    }
  }, width)
}
