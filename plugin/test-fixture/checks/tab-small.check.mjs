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

for (const [width, height] of [[400, 600], [400, 500], [320, 300]]) {
  for (const held of [false, true]) {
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
