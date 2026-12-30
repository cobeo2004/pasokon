// A small tab with a request as long as one may be: the picture keeps its height, More's question
// fits in it, and the page does not scroll.

import assert from 'node:assert/strict'
import { check, control, LIVE } from './harness.mjs'
import { choose, noScroll } from './tab-page.mjs'

const LEAST = 130

const pictureHeight = (page) => page.evaluate(`document.querySelector('.pk-view').getBoundingClientRect().height`)
/** How far More's question reaches past each side of the picture, where it does. */
const past = (page) =>
  page.evaluate(`(() => {
    const box = document.querySelector('.pk-tab-question .pk-confirm').getBoundingClientRect()
    const view = document.querySelector('.pk-view').getBoundingClientRect()
    return [view.top - box.top, box.bottom - view.bottom, view.left - box.left, box.right - view.right].map((px) => Math.max(0, Math.round(px)))
  })()`)

/** The lease strip's buttons that cannot be seen without scrolling it. */
const scrolledAway = (page) =>
  page.evaluate(`(() => {
    const strip = document.querySelector('.pk-lease').getBoundingClientRect()
    return [...document.querySelectorAll('.pk-lease button')]
      .filter((b) => b.getClientRects().length)
      .filter((b) => b.getBoundingClientRect().top < strip.top || b.getBoundingClientRect().bottom > strip.bottom + 0.5)
      .map((b) => b.textContent)
  })()`)

const SIZES = [[400, 600], [400, 500], [320, 300]]

check('on the narrowest tab the buttons cover whole lines, so no word runs into them', { page: 'tab', width: 320, height: 300, scenario: 'agent-asks' }, async (page) => {
  await page.waitFor(LIVE)
  const [row, strip] = await page.evaluate(`['.pk-strip > .pk-actions', '.pk-strip'].map((s) => document.querySelector(s).clientWidth)`)
  assert.equal(row, strip - 16) // all of the strip but its padding
})

for (const [width, height] of SIZES) {
  for (const held of [false, true]) {
    for (const scenario of ['long-reason', 'agent-asks']) {
      const name = `the strip's buttons stay in view (${width}x${height}, ${scenario}${held ? ', in control' : ''})`
      check(name, { page: 'tab', width, height, scenario }, async (page) => {
        await page.waitFor(LIVE)
        if (held) await control(page)
        assert.deepEqual(await scrolledAway(page), [])
      })
    }
    const name = `a long request leaves the picture its height and room for More's question (${width}x${height}${held ? ', in control' : ''})`
    check(name, { page: 'tab', width, height, scenario: 'long-reason' }, async (page) => {
      await page.waitFor(LIVE)
      if (held) await control(page)
      assert.ok((await pictureHeight(page)) >= LEAST, `the picture is ${await pictureHeight(page)} px`)
      await noScroll(page)
      // The tab's More has no Delete, so these are all the questions it asks.
      for (const item of ['Stop…', 'Reset…']) {
        await choose(page, 'More', item)
        assert.ok((await pictureHeight(page)) >= LEAST, item)
        assert.deepEqual(await past(page), [0, 0, 0, 0], `${item} is inside the picture`)
        await noScroll(page)
        await page.act({ key: 'Escape' })
      }
    })
  }
}
