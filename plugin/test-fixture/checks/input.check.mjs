// What goes to the Space while in control, and how the keyboard gets out again.

import assert from 'node:assert/strict'
import { setTimeout as sleep } from 'node:timers/promises'
import {
  check,
  YOURS,
  textOf,
  shown,
  reads,
  focusIsCanvas,
  count,
  sent,
  short,
  until,
  picture,
  at,
  control
} from './harness.mjs'

check('a drag and typing arrive in order, at the right places', { page: 'tab' }, async (page) => {
  await control(page)
  const rect = await picture(page)
  assert.ok(rect.left > rect.box.left + 20, 'the tab has a letterbox to test against')
  await page.act({ click: [rect.box.left + 5, rect.top + 40] }) // in the letterbox: ignored
  await page.act({ drag: [...at(rect, 0.25, 0.25), ...at(rect, 0.75, 0.5)] })
  await page.act({ type: 'ls' })
  const events = await until('the last key', async () => {
    const all = sent(await page.calls())
    return all.some((e) => short(e) === 'KeyS-') && all
  })
  const rest = events.filter((e) => e.kind !== 'move')
  assert.deepEqual(rest.map(short), ['left+', 'left-', 'KeyL+', 'KeyL-', 'KeyS+', 'KeyS-'])
  const near = (e, x, y) => Math.abs(e.x - x) < 0.005 && Math.abs(e.y - y) < 0.005
  assert.ok(near(rest[0], 0.25, 0.25), `pressed at ${rest[0].x}, ${rest[0].y}`)
  assert.ok(near(rest[1], 0.75, 0.5), `let go at ${rest[1].x}, ${rest[1].y}`)
  const dragged = events.slice(events.indexOf(rest[0]) + 1, events.indexOf(rest[1]))
  assert.ok(dragged.length >= 3, `the drag keeps its shape: ${dragged.length} points`)
  assert.ok(dragged.every((e, i) => e.kind === 'move' && (i === 0 || e.x >= dragged[i - 1].x)))
  // The scenario's lease is epoch 1, so taking it makes 2.
  assert.deepEqual([...new Set(events.map((e) => e.epoch))], [2])
})

check('the wheel in control scrolls in CSS pixels, down positive', {}, async (page) => {
  await control(page)
  await page.act({ wheel: [...at(await picture(page), 0.5, 0.5), 0, 120] })
  const scroll = await until('a scroll', async () => sent(await page.calls()).find((e) => e.kind === 'scroll'))
  assert.deepEqual([scroll.dx, scroll.dy], [0, 120])
})

check('a right click in control goes to the Space, and opens no menu here', {}, async (page) => {
  await control(page)
  await page.evaluate(`addEventListener('contextmenu', (e) => (window.prevented = e.defaultPrevented))`)
  await page.act({ rightclick: '.pk-canvas' })
  await until('the release', async () => sent(await page.calls()).some((e) => short(e) === 'right-'))
  assert.equal(await page.evaluate('window.prevented'), true)
  assert.ok(sent(await page.calls()).some((e) => short(e) === 'right+'))
})

check('Control+Option leaves the canvas and keeps the lease', {}, async (page) => {
  await control(page)
  await page.act({ key: 'Control+Alt' })
  assert.equal(await focusIsCanvas(page), false)
  await until('the releases', async () => sent(await page.calls()).filter((e) => !e.down).length >= 2)
  await page.act({ type: 'x' })
  await sleep(500)
  const calls = await page.calls()
  assert.ok(!sent(calls).some((e) => e.code === 'KeyX'))
  assert.equal(count(calls, 'lease.handBack'), 0)
  assert.equal(await textOf(page, '.pk-strip-text'), YOURS)
})

check("Command+V says whose clipboard was pasted, once in a page's life", {}, async (page) => {
  await control(page)
  assert.equal(await shown(page, '.pk-notice'), false)
  await page.act({ key: 'Meta+v' })
  await reads(page, '.pk-notice', "That pasted this computer's clipboard. To paste from your Mac, open the full tab and use Send my clipboard.")
  await page.act({ click: '.pk-hand-back' })
  await page.act({ key: 'Meta+Enter' })
  await page.waitFor(`document.querySelector('.pk-notice').hidden`)
  await control(page)
  await page.act({ key: 'Meta+v' })
  assert.equal(await shown(page, '.pk-notice'), false)
})
