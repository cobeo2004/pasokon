// The picture counts once it is painted: until then the page says it is connecting, and sends nothing.

import assert from 'node:assert/strict'
import { setTimeout as sleep } from 'node:timers/promises'
import { at, check, LIVE, picture, reads, sent, short, until } from './harness.mjs'

const CONNECTING = 'Connecting to the desktop…'
const went = async (page) => sent(await page.calls()).map(short)
const OPENED_IN_CONTROL = { page: 'tab', scenario: 'human-in-control', hold: ['viewer.open'] }

check('a tab opened in control: a press before the picture is painted sends nothing, and the first one after it arrives', OPENED_IN_CONTROL, async (page) => {
  // Frames arrive from here, and no animation frame runs.
  await page.evaluate(`(() => {
    window.paints = []
    window.paintNow = window.requestAnimationFrame
    window.requestAnimationFrame = (run) => window.paints.push(run)
  })()`)
  await page.act({ release: 'viewer.open' })
  await page.waitFor('window.paints.length > 0', { what: 'a picture to arrive' })
  await reads(page, '.pk-overlay-text', CONNECTING)
  await page.act({ click: at(await picture(page), 0.5, 0.25) })
  await page.act({ key: 'a' })
  await sleep(400)
  assert.deepEqual(await went(page), [])
  await page.evaluate(`(() => {
    window.requestAnimationFrame = window.paintNow
    window.paints.splice(0).forEach((run) => run(performance.now()))
  })()`)
  await page.waitFor(LIVE, { what: 'the picture' })
  await sleep(300)
  assert.deepEqual(await went(page), [], 'nothing was kept for later')
  await page.act({ click: at(await picture(page), 0.5, 0.25) })
  await until('the press', async () => (await went(page)).includes('left-'))
  assert.deepEqual((await went(page)).filter((event) => event !== 'move'), ['left+', 'left-'])
})
