// A list or a view that closes must not leave the focus on a button the person did not go back to.

import assert from 'node:assert/strict'
import { setTimeout as sleep } from 'node:timers/promises'
import { check, count, LIVE, reads, sent, short, shown } from './harness.mjs'
import { click, refuse, scenario } from './sidebar-steps.mjs'

const fixture = (name, input) => ({ fixture: { name, input } })
const run = (op) => fixture('space.run', { spaceId: 'app', op })
const onTake = (page) => page.evaluate(`document.activeElement.matches('.pk-take')`)
const focused = (page) => page.evaluate('document.activeElement.textContent')

/** A space, letters and Enter, which must take no control, open nothing and reach no computer. */
async function doNothing(page) {
  await page.clearCalls()
  for (const step of [{ type: ' ' }, { type: 'b' }, { type: ' ' }, { key: 'Enter' }]) await page.act(step)
  await sleep(600)
  const calls = await page.calls()
  assert.equal(count(calls, 'lease.take'), 0)
  assert.deepEqual(sent(calls).map(short), [])
  assert.equal(await page.evaluate(`document.querySelectorAll('.pk-menu-list:not([hidden]), .pk-note:not([hidden])').length`), 0)
}

/** The No room list, opened by a Restart whose answer finds the person back on Take Control. */
async function noRoom(page) {
  await page.waitFor(LIVE)
  await page.act(refuse('not_enough_memory', 'Not enough memory to start another computer.'))
  await page.act({ hold: 'space.run' })
  await click(page, '.pk-actions-box', 'More')
  await click(page, '.pk-menu-list', 'Restart')
  await sleep(200)
  for (let i = 0; i < 8 && !(await onTake(page)); i++) await page.act({ key: 'Shift+Tab' })
  assert.equal(await onTake(page), true, 'on Take Control')
  await page.act({ release: 'space.run' })
  await page.waitFor(`document.activeElement.closest('.pk-room') !== null`, { what: 'the list to open' })
}

for (const [how, close] of [
  ['by itself', (page) => page.act(fixture('space.run', { spaceId: 'app', op: 'delete' }))],
  ['by Close', (page) => click(page, '.pk-room', 'Close')]
]) {
  check(`the No room list closing ${how} on another computer leaves the focus on its name`, { scenario: 'agent-working' }, async (page) => {
    await noRoom(page)
    await page.act(scenario('docs-focused'))
    await reads(page, '.pk-heading', 'docs')
    await close(page)
    await sleep(600)
    assert.equal(await shown(page, '.pk-room'), false)
    assert.equal(await focused(page), 'docs')
    await doNothing(page)
  })
}

check('the No room list closing by itself on the same computer leaves the focus on its name', { scenario: 'agent-working' }, async (page) => {
  await noRoom(page)
  await page.act({ key: 'Tab' })
  assert.equal(await focused(page), 'Stop…')
  await page.act(run('stop'))
  await sleep(1500)
  await page.act(run('start'))
  await page.waitFor(`document.querySelector('.pk-room').hidden`, { what: 'the list to close' })
  await sleep(600)
  assert.equal(await focused(page), 'app')
  await doNothing(page)
})

check('Close in the logs after another computer came on show does not go back to More', { scenario: 'another-asks' }, async (page) => {
  await page.waitFor(LIVE)
  await click(page, '.pk-actions-box', 'More')
  await click(page, '.pk-menu-list', 'Logs')
  await sleep(300)
  await page.act(scenario('docs-focused'))
  await reads(page, '.pk-heading', 'docs')
  await click(page, '.pk-logs', 'Close')
  await sleep(600)
  assert.equal(await focused(page), 'Computers')
  await doNothing(page)
})
