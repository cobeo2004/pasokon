// A start refused for room while the person is typing: the list opens and is announced, and what they
// type goes on to where it was going.

import assert from 'node:assert/strict'
import { setTimeout as sleep } from 'node:timers/promises'
import { check, control, LIVE, reads, sent, shown, textOf } from './harness.mjs'
import { click } from './sidebar-steps.mjs'

/** The keys that reached the computer's desktop, as typed. */
const typed = async (page) =>
  sent(await page.calls())
    .filter((event) => event.kind === 'key' && event.down)
    .map((event) => event.key)
    .join('')

/** Start asked of `app` and not yet answered, and the person in control of another computer. */
async function awaited(page) {
  await reads(page, '.pk-heading', 'app')
  await page.act({ hold: 'space.run' })
  await click(page, '.pk-overlay', 'Start')
  await page.act({ click: '.pk-computer[data-id="docs"]' })
  await reads(page, '.pk-heading', 'docs')
  await page.waitFor(LIVE, { what: 'a picture' })
  await control(page)
}

/** The refusal arrives: the list is there, and said. */
async function refused(page) {
  await page.act({ release: 'space.run' })
  await page.waitFor(`document.querySelector('.pk-room')?.hidden === false`, { what: 'the list' })
  await sleep(200)
  assert.equal(await textOf(page, '.pk-news'), await textOf(page, '.pk-room .pk-part-heading'))
}

check('a refusal that arrives while typing to a desktop takes no focus: all six letters arrive', { scenario: 'limit-reached' }, async (page) => {
  await awaited(page)
  await page.act({ type: 'abc' })
  await refused(page)
  await page.act({ type: 'def' })
  await page.waitFor(`true`)
  await sleep(300)
  assert.equal(await typed(page), 'abcdef')
  assert.equal(await shown(page, '.pk-room'), true)
})

check('a refusal that arrives while writing the hand-back note leaves the note to go on', { scenario: 'limit-reached' }, async (page) => {
  await awaited(page)
  await page.act({ click: '.pk-hand-back' })
  await page.waitFor(`document.querySelector('.pk-note').hidden === false`)
  await page.act({ type: 'one ' })
  await refused(page)
  await page.act({ type: 'two' })
  await sleep(100)
  assert.equal(await page.evaluate(`document.querySelector('.pk-note textarea').value`), 'one two')
})
