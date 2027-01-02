// A small tab with a request as long as one may be: the picture keeps its height, More's question
// fits in it, and the page does not scroll.

import assert from 'node:assert/strict'
import { check, control, LIVE, until } from './harness.mjs'
import { choose, noScroll, press } from './tab-page.mjs'

const LEAST = 130

const pictureHeight = (page) => page.evaluate(`document.querySelector('.pk-view').getBoundingClientRect().height`)
/** How far More's question reaches past each side of the picture, where it does. */
const past = (page) =>
  page.evaluate(`(() => {
    const box = document.querySelector('.pk-tab-question .pk-confirm').getBoundingClientRect()
    const view = document.querySelector('.pk-view').getBoundingClientRect()
    return [view.top - box.top, box.bottom - view.bottom, view.left - box.left, box.right - view.right].map((px) => Math.max(0, Math.round(px)))
  })()`)

/** How far the note's buttons reach over its text box. */
const covered = `document.querySelector('.pk-note textarea').getBoundingClientRect().bottom - document.querySelector('.pk-note .pk-actions').getBoundingClientRect().top`

/** The buttons among these that cannot be seen and pressed without scrolling. */
const unseen = (page, buttons = '.pk-lease button') =>
  page.evaluate(`(() => {
    const lease = document.querySelector('.pk-lease').getBoundingClientRect()
    return [...document.querySelectorAll('${buttons}')]
      .filter((b) => b.getClientRects().length)
      .filter((b) => {
        const box = b.getBoundingClientRect()
        const under = document.elementFromPoint(box.x + box.width / 2, box.y + box.height / 2)
        return box.top < lease.top || box.bottom > lease.bottom + 0.5 || !b.contains(under)
      })
      .map((b) => b.textContent)
  })()`)

/** Command+V, which puts the paste notice under the picture and so takes height from it. */
async function pasted(page) {
  await page.act({ key: 'Meta+v' })
  await page.waitFor(`document.querySelector('.pk-notice').hidden === false`)
}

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
        assert.deepEqual(await unseen(page), [])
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

for (const [width, height] of [[400, 220], [320, 260], [700, 220]]) {
  for (const scenario of ['long-reason', 'agent-asks']) {
    const name = `on a very short tab the strip's buttons stay in view (${width}x${height}, ${scenario})`
    check(name, { page: 'tab', width, height, scenario }, async (page) => {
      await page.waitFor(LIVE)
      assert.deepEqual(await unseen(page), [], 'before control')
      await control(page)
      assert.deepEqual(await unseen(page), [], 'in control')
      await pasted(page)
      assert.deepEqual(await unseen(page), [], 'with the paste notice')
      await noScroll(page)
    })
  }
}

for (const scenario of ['long-reason', 'agent-asks']) {
  check(`the hand-back note's buttons are in view on a short tab (400x400, ${scenario})`, { page: 'tab', width: 400, height: 400, scenario }, async (page) => {
    await control(page)
    await pasted(page)
    await page.act({ click: '.pk-hand-back' })
    await page.waitFor(`document.querySelector('.pk-note').hidden === false`)
    assert.deepEqual(await unseen(page, '.pk-note button'), [])
    await noScroll(page)
  })
}

// The note is taller than what a small tab leaves the strip, so the strip scrolls: the note's own
// buttons stay at the foot of what is seen, clear of what is typed, and the picture keeps its height.
for (const height of [400, 440, 500]) {
  const name = `with the longest request the note's buttons and text are in view, and the picture keeps its height (400x${height})`
  check(name, { page: 'tab', width: 400, height, scenario: 'long-reason' }, async (page) => {
    await control(page)
    await page.act({ click: '.pk-hand-back' })
    await page.waitFor(`document.querySelector('.pk-note').hidden === false`)
    await page.act({ type: 'done' })
    assert.deepEqual(await unseen(page, '.pk-note button'), [])
    assert.ok((await page.evaluate(covered)) <= 0.5, 'the buttons lie over the text box')
    assert.deepEqual(await unseen(page, '.pk-note textarea'), [], 'the text box')
    assert.ok((await pictureHeight(page)) >= LEAST, `the picture is ${await pictureHeight(page)} px`)
    await noScroll(page)
  })
}

// Before anything is typed, so nothing has scrolled the strip to where the typing is.
for (const [width, height, scenario] of [[400, 400, 'agent-asks'], [400, 440, 'agent-asks'], [400, 400, 'agent-working'], [700, 400, 'agent-asks']]) {
  check(`the hand-back note opens with its whole text box in view (${width}x${height}, ${scenario})`, { page: 'tab', width, height, scenario }, async (page) => {
    await control(page)
    await page.act({ click: '.pk-hand-back' })
    await page.waitFor(`document.querySelector('.pk-note').hidden === false`)
    assert.ok((await page.evaluate(covered)) <= 0.5, `the buttons lie ${await page.evaluate(covered)} px over the text box`)
    assert.deepEqual(await unseen(page, '.pk-note textarea, .pk-note button'), [])
  })
}

const WHY = 'The computer did not answer.'

/** The note written, Hand Back to Agent pressed, and the worker turning it down. */
async function refused(page) {
  await control(page)
  await page.act({ click: '.pk-hand-back' })
  await page.waitFor(`document.querySelector('.pk-note').hidden === false`)
  await page.act({ type: 'Signed in.' })
  await page.evaluate(`(() => {
    const real = window.orca.plugin.request
    window.orca.plugin.request = (name, input, options) =>
      name === 'lease.handBack'
        ? Promise.resolve({ ok: false, error: { code: 'backend_failed', message: '${WHY}' } })
        : real(name, input, options)
  })()`)
  await page.act({ click: '.pk-send' })
  await page.waitFor(`document.querySelector('.pk-note .pk-error').textContent === '${WHY}'`, { what: 'the reason' })
}

/** The ends of the reason at which it is not what is on top: covered, or out of view. */
const buried = (page) =>
  page.evaluate(`(() => {
    const why = document.querySelector('.pk-note .pk-error')
    const box = why.getBoundingClientRect()
    return [['top', box.top + 2], ['bottom', box.bottom - 2]]
      .filter(([, y]) => [box.left + 4, box.left + box.width / 2].some((x) => document.elementFromPoint(x, y) !== why))
      .map(([end]) => end)
  })()`)

async function readable(page) {
  assert.deepEqual(await buried(page), [], 'the reason is covered or out of view')
  assert.deepEqual(await unseen(page, '.pk-note .pk-send'), [])
  assert.equal(await page.evaluate(`document.querySelector('.pk-note textarea').value`), 'Signed in.')
}

for (const [width, height] of [[400, 300], [400, 400], [400, 500], [700, 400]]) {
  for (const scenario of ['agent-asks', 'long-reason']) {
    const name = `a hand back that fails says why where it can be read, and keeps the note (${width}x${height}, ${scenario})`
    check(name, { page: 'tab', width, height, scenario }, async (page) => {
      await refused(page)
      await readable(page)
    })
  }
}

check('a second hand back that fails with the same words brings them into view again', { page: 'tab', width: 400, height: 400, scenario: 'long-reason' }, async (page) => {
  await refused(page)
  // Read back a little: the buttons stay at the foot, and the reason goes behind them.
  await page.evaluate(`document.querySelector('.pk-lease').scrollTop -= 40`)
  assert.notDeepEqual(await buried(page), [], 'the reason has gone behind the buttons')
  assert.deepEqual(await unseen(page, '.pk-note .pk-send'), [])
  // By its place: a click by selector scrolls first, which could bring the reason up by itself.
  await page.act({
    click: await page.evaluate(`(() => { const box = document.querySelector('.pk-send').getBoundingClientRect()
      return [box.x + box.width / 2, box.y + box.height / 2] })()`)
  })
  await until('the reason in view', async () => (await buried(page)).length === 0)
  await readable(page)
})

/** The words and buttons of the question on show of which the top or the bottom line cannot be seen. */
const unread = (page) =>
  page.evaluate(`[...document.querySelectorAll('.pk-tab-question .pk-confirm:not([hidden]) :is(p, button)')]
    .filter((n) => {
      const box = n.getBoundingClientRect()
      return ![box.top + 2, box.bottom - 2].every((y) => n.contains(document.elementFromPoint(box.x + box.width / 2, y)))
    })
    .map((n) => n.textContent)`)

for (const scenario of ['long-reason', 'agent-asks']) {
  for (const state of ['', ', in control', ', with the note open']) {
    const name = `More's Reset question is read whole on a tab of 320x260 (${scenario}${state})`
    check(name, { page: 'tab', width: 320, height: 260, scenario }, async (page) => {
      await page.waitFor(LIVE)
      if (state) await control(page)
      if (state === ', with the note open') await press(page, `document.querySelector('.pk-hand-back')`)
      await choose(page, 'More', 'Reset…')
      assert.deepEqual(await unread(page), [])
      await noScroll(page)
    })
  }
}
