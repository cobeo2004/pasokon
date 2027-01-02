// A computer's project in the sidebar, from a first sync to a narrow frame of long names. The full
// tab's Project menu has project-tab.check.mjs.
import assert from 'node:assert/strict'
import { setTimeout as sleep } from 'node:timers/promises'
import { check, focused, reads } from './harness.mjs'
import { again, IN_CONTROL, ran, slow } from './project-steps.mjs'
import { button, click, onShow } from './sidebar-steps.mjs'

const panel = (name, scenario, run, width = 280) => check(`project: ${name} (panel)`, { page: 'panel', width, scenario }, run)

/** Long enough for a button that has just appeared to take a press. */
const later = () => sleep(600)
const SECTION = '.pk-project'
const ACTIONS = '.pk-project-actions button'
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
