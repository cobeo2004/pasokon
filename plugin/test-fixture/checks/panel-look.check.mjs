// How the sidebar panel looks: its order, its width, long names and contrast.

import assert from 'node:assert/strict'
import { setTimeout as sleep } from 'node:timers/promises'
import { check, LIVE, textOf, shown, reads } from './harness.mjs'

const LONG = 'Quarterly reconciliation and reporting scratch machine'
const row = (id) => `.pk-computer[data-id="${id}"]`
const openMenu = { click: '.pk-menu > button' }

check('one column: the row that needs you, the shown Space, then the computers', { scenario: 'another-asks' }, async (page) => {
  await page.waitFor(LIVE)
  const tops = await page.evaluate(`['.pk-needs', '.pk-heading', '.pk-meta', '.pk-strip', '.pk-canvas', '.pk-open-tab', '.pk-computers']
    .map((selector) => document.querySelector(selector).getBoundingClientRect().top)`)
  assert.deepEqual(tops, [...tops].sort((a, b) => a - b))
  assert.equal(await textOf(page, '.pk-heading'), 'app')
  assert.equal(await textOf(page, '.pk-meta'), 'Docker · Running')
  assert.equal(await textOf(page, '.pk-count'), '2 of 3 running')
  assert.equal(await textOf(page, row('docs')), 'docsRunningNeeds you')
})

/** What reaches past either side of the page. */
export const wide = (page) =>
  page.evaluate(`(() => {
    const width = document.documentElement.clientWidth
    const past = [...document.querySelectorAll('.pk-panel *')].filter((node) => {
      if (!node.getClientRects().length || node.closest('.pk-sr')) return false
      const box = node.getBoundingClientRect()
      return box.right > width + 0.5 || box.left < -0.5
    })
    // Text that is cut with an ellipsis reaches past its own box by design.
    return [document.documentElement.scrollWidth - width, past.filter((n) => !n.closest('.pk-cut')).map((n) => n.className || n.tagName)]
  })()`)

for (const name of [
  'six-computers',
  'another-asks',
  'lease-asks',
  'lease-human-asked',
  'suspended',
  'status-failed',
  'status-busy',
  'not-ready',
  'empty',
  'not-local',
  'no-workspace'
]) {
  check(`nothing scrolls sideways at 280 px: ${name}`, { scenario: name, width: 280 }, async (page) => {
    await page.waitFor(`document.querySelector('.pk-computers').getClientRects().length > 0`)
    await sleep(500)
    assert.deepEqual(await wide(page), [0, []])
  })
}

check('at 280 px the open menu and a question stay inside the panel', { width: 280 }, async (page) => {
  await page.waitFor(LIVE)
  await page.act(openMenu)
  assert.deepEqual(await wide(page), [0, []])
  await page.act({ key: 'End' })
  await page.act({ key: 'Enter' })
  assert.equal(await shown(page, '.pk-actions-box .pk-confirm'), true)
  assert.deepEqual(await wide(page), [0, []])
})

check('a long name is cut with … and is whole in its title', { scenario: 'six-computers', width: 280 }, async (page) => {
  await page.waitFor(LIVE)
  const cut = (selector) =>
    page.evaluate(`(() => { const n = document.querySelector('${selector}'); return [n.scrollWidth > n.clientWidth, n.title, getComputedStyle(n).textOverflow] })()`)
  assert.deepEqual(await cut(`${row('long')} .pk-computer-name`), [true, LONG, 'ellipsis'])
  assert.deepEqual(await cut('.pk-needs-name'), [true, LONG, 'ellipsis'])
  assert.equal(await shown(page, `${row('long')} .pk-computer-asks`), true, 'the request is still to be seen')
  await page.act({ click: row('long') })
  await reads(page, '.pk-heading', LONG)
  assert.deepEqual(await cut('.pk-heading'), [true, LONG, 'ellipsis'])
  assert.deepEqual(await wide(page), [0, []])
})

/** The blank left after a cut name: its box less the longest start of it that fits there with its …. */
const blank = (page) =>
  page.evaluate(`(() => {
    const name = document.querySelector('.pk-needs-name')
    const probe = name.cloneNode()
    probe.style.cssText = 'position:absolute;visibility:hidden;width:auto;overflow:visible'
    name.parentElement.append(probe)
    const room = name.getBoundingClientRect().width
    let fits = 0
    for (let length = 1; length < name.textContent.length; length++) {
      probe.textContent = name.textContent.slice(0, length) + '…'
      const width = probe.getBoundingClientRect().width
      if (width <= room + 0.05) fits = width
    }
    probe.remove()
    return room - fits
  })()`)

for (const width of [280, 340, 480]) {
  check(`at ${width} px "needs you" follows a cut name, and the room left over is before Show`, { scenario: 'six-computers', width }, async (page) => {
    await page.waitFor(LIVE)
    await sleep(200)
    const left = await blank(page)
    assert.ok(left < 1.5, `${left.toFixed(1)} px of blank after the …`)
    const [name, rest, button] = await page.evaluate(`['.pk-needs-name', '.pk-needs-rest', '.pk-needs button']
      .map((selector) => document.querySelector(selector).getBoundingClientRect().toJSON())`)
    assert.ok(Math.abs(rest.left - name.right) < 0.5)
    assert.ok(button.left - rest.right >= 8 - 0.5)
  })
}

/** The lowest WCAG contrast among the pieces of text on show, and whose it is. */
export const faintest = (page) =>
  page.evaluate(`(() => {
    const light = (css) => {
      const [r, g, b] = css.match(/[\\d.]+/g).slice(0, 3).map((v) => (v / 255 <= 0.04045 ? v / 255 / 12.92 : ((v / 255 + 0.055) / 1.055) ** 2.4))
      return 0.2126 * r + 0.7152 * g + 0.0722 * b
    }
    let worst = [99, '']
    for (const node of document.querySelectorAll('.pk-panel *')) {
      const text = [...node.childNodes].filter((c) => c.nodeType === 3).map((c) => c.textContent).join('').trim()
      // Off buttons and the picture's own box are not what this asks about.
      if (!text || !node.getClientRects().length || node.closest('.pk-sr, [aria-disabled="true"], .pk-screen')) continue
      if (getComputedStyle(node).opacity === '0') continue
      let back = node
      while (getComputedStyle(back).backgroundColor === 'rgba(0, 0, 0, 0)') back = back.parentElement
      const [high, low] = [light(getComputedStyle(node).color), light(getComputedStyle(back).backgroundColor)].sort((a, b) => b - a)
      const found = (high + 0.05) / (low + 0.05)
      if (found < worst[0]) worst = [found, text]
    }
    return worst
  })()`)

for (const theme of ['light', 'dark']) {
  for (const name of ['six-computers', 'not-ready']) {
    check(`text is readable in ${theme}: ${name}`, { scenario: name, theme }, async (page) => {
      await page.waitFor(`document.querySelector('.pk-computer') !== null`)
      await page.act({ hover: row('docs') })
      const [found, text] = await faintest(page)
      assert.ok(found >= 4.5, `"${text}" is ${found.toFixed(1)}:1`)
      await page.act({ click: row('docs') })
      await sleep(200)
      const [after, whose] = await faintest(page)
      assert.ok(after >= 4.5, `"${whose}" is ${after.toFixed(1)}:1 on the current row`)
    })
  }
}
