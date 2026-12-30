// While More asks its question, the picture under it cannot be pressed or reached, at any width.

import assert from 'node:assert/strict'
import { setTimeout as sleep } from 'node:timers/promises'
import { at, check, control, count, focused, focusIsCanvas, LIVE, picture, shown, until, sent } from './harness.mjs'
import { choose, press, questionShown, WIDTHS } from './tab-page.mjs'

/** Points on the picture itself, which is where a press would count, that are off the question. */
async function beside(page) {
  const drawn = await picture(page)
  const points = [[0.03, 0.03], [0.97, 0.03], [0.03, 0.97], [0.97, 0.97], [0.5, 0.05], [0.5, 0.95]].map(([x, y]) => at(drawn, x, y))
  const off = await page.evaluate(`(() => {
    const box = document.querySelector('.pk-tab-question .pk-confirm').getBoundingClientRect()
    return ${JSON.stringify(points)}.filter(([x, y]) => x < box.left || x > box.right || y < box.top || y > box.bottom)
  })()`)
  assert.ok(off.length >= 2, `only ${off.length} points are off the question`)
  return off
}

/** Whether the picture's own message box can be seen. */
const boxSeen = (page) => page.evaluate(`getComputedStyle(document.querySelector('.pk-overlay-box')).visibility === 'visible'`)
const hint = (page) => page.evaluate(`getComputedStyle(document.querySelector('.pk-hint')).opacity`)
const under = (page, [x, y]) => page.evaluate(`document.elementFromPoint(${x}, ${y}).className`)
/** Whether the focus is on the picture or on anything that lies over it. */
const inPicture = (page) => page.evaluate(`Boolean(document.activeElement.closest('.pk-screen'))`)

async function tabRound(page) {
  for (const key of ['Shift+Tab', 'Tab']) {
    for (let i = 0; i < 8; i++) {
      await page.act({ key })
      assert.equal(await inPicture(page), false, `${key} does not reach under the question`)
    }
  }
}

for (const width of WIDTHS) {
  const tab = { page: 'tab', width }

  check(`a press beside More's question takes no control and shows no hint (${width})`, tab, async (page) => {
    await page.waitFor(LIVE)
    await choose(page, 'More', 'Reset…')
    for (const point of await beside(page)) {
      await page.act({ hover: point })
      assert.equal(await hint(page), '0', 'no "Click to take control"')
      await page.act({ click: point })
      assert.equal(await focused(page), 'Cancel', 'the question keeps the focus')
    }
    await sleep(300)
    assert.equal(count(await page.calls(), 'lease.take'), 0)
    assert.equal(await questionShown(page), true)
    await tabRound(page)
    await press(page, `document.querySelector('.pk-tab-question .pk-actions button')`) // Cancel
    assert.equal(await questionShown(page), false)
    // The layer has gone with it.
    const middle = at(await picture(page), 0.5, 0.25)
    assert.equal(await under(page, middle), 'pk-canvas')
    await page.act({ hover: middle })
    assert.equal(await hint(page), '1')
    await page.act({ click: middle })
    await until('control', async () => count(await page.calls(), 'lease.take') === 1)
  })

  check(`with control held, nothing done beside the question reaches the computer (${width})`, tab, async (page) => {
    await control(page)
    await choose(page, 'More', 'Reset…')
    await sleep(200)
    await page.clearCalls()
    for (const point of await beside(page)) {
      await page.act({ hover: point })
      await page.act({ click: point })
      await page.act({ rightclick: point })
      await page.act({ wheel: [...point, 0, 120] })
    }
    await tabRound(page)
    await page.act({ key: 'a' })
    await sleep(300)
    assert.equal(count(await page.calls(), 'viewer.input'), 0)
    assert.equal(await focusIsCanvas(page), false)
    await press(page, `document.querySelector('.pk-tab-question .pk-actions button')`)
    await page.act({ click: at(await picture(page), 0.5, 0.25) })
    await until('input again', async () => sent(await page.calls()).some((e) => e.kind === 'button'))
  })

  check(`More's question hides and covers the picture's box, its own Stop question included (${width})`, { ...tab, scenario: 'status-suspended-idle' }, async (page) => {
    const stop = `[...document.querySelectorAll('.pk-overlay button')].find((n) => n.textContent === 'Stop')`
    await page.waitFor(`Boolean(${stop})`)
    await press(page, stop)
    assert.equal(await shown(page, '.pk-overlay .pk-confirm'), true)
    assert.equal(await boxSeen(page), true)
    await choose(page, 'More', 'Reset…')
    assert.equal(await boxSeen(page), false, 'one box shows')
    const buttons = await page.evaluate(`[...document.querySelectorAll('.pk-overlay .pk-confirm button')].map((n) => {
      const box = n.getBoundingClientRect()
      const point = [box.x + box.width / 2, box.y + box.height / 2]
      const top = document.elementFromPoint(...point)
      return { point, covered: Boolean(top.closest('.pk-tab-question')), bare: top.classList.contains('pk-tab-question') }
    })`)
    assert.deepEqual(buttons.map((b) => b.covered), [true, true], 'neither can be pressed')
    for (const { point } of buttons.filter((b) => b.bare)) await page.act({ click: point })
    await tabRound(page)
    await page.act({ key: 'Escape' })
    await until('More to be done', async () => !(await questionShown(page)))
    assert.equal(await boxSeen(page), true, 'the box is back')
    assert.equal(await shown(page, '.pk-overlay .pk-confirm'), true, 'the other question is still there')
    assert.equal(count(await page.calls(), 'space.run'), 0)
    await press(page, `document.querySelector('.pk-overlay .pk-confirm button')`)
    assert.equal(await shown(page, '.pk-overlay .pk-confirm'), false)
  })
}

check('a question that is withdrawn takes its layer with it', { page: 'tab' }, async (page) => {
  await page.waitFor(LIVE)
  await choose(page, 'More', 'Stop…')
  await page.act({ fixture: { name: 'fixture.set', input: { name: 'status-stopped' } } })
  await until('the withdrawal', async () => !(await questionShown(page)))
  const start = `[...document.querySelectorAll('.pk-overlay button')].find((n) => n.textContent === 'Start')`
  await page.waitFor(`Boolean(${start})`)
  await press(page, start)
  await until('the start', async () => count(await page.calls(), 'space.run') === 1)
})
