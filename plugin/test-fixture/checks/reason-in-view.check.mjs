// Why a hand back or Take Control failed stays in view, and moves nothing for someone elsewhere.

import assert from 'node:assert/strict'
import { setTimeout as sleep } from 'node:timers/promises'
import { check, control, LIVE } from './harness.mjs'
import { click } from './sidebar-steps.mjs'
import { press } from './tab-page.mjs'

const WHY = 'The computer did not answer.'
/** Longer than a very short strip shows. */
const LONG_WHY = `${WHY} `.repeat(8).trim()
const REQUESTS = ['agent-asks', 'long-reason']
const SEND = `[...document.querySelectorAll('.pk-note button')].find((b) => /Hand Back to/.test(b.textContent))`
const IN_NOTE = '.pk-note .pk-error'
const IN_STRIP = '.pk-lease > .pk-error'

/**
 * From now these requests fail, each after its wait in ms: the input with the usual words, the lease
 * requests with `why`. The fixture's worker can answer `stale_lease` to `lease.handBack` through
 * `fixture.act`, but cannot refuse a lease request with another error, so the page's own `orca` does.
 */
const fail = (page, waits, why = WHY) =>
  page.evaluate(`(() => {
    const plugin = window.orca.plugin
    const real = plugin.request
    const waits = ${JSON.stringify(waits)}
    const no = (message) => ({ ok: false, error: { code: 'backend_failed', message } })
    plugin.request = (name, input, options) => {
      if (!(name in waits)) return real(name, input, options)
      const answer = no(name === 'viewer.input' ? ${JSON.stringify(WHY)} : ${JSON.stringify(why)})
      return new Promise((done) => setTimeout(() => done(answer), waits[name]))
    }
  })()`)

/** Whether the first line of what this finds can be seen, and whether all of it can. */
const seen = (page, selector) =>
  page.evaluate(`(() => {
    const node = document.querySelector('${selector}')
    if (!node?.getClientRects().length) return { first: false, all: false }
    const box = node.getBoundingClientRect()
    const at = (y) => document.elementFromPoint(box.x + 20, y) === node
    const first = at(box.top + parseFloat(getComputedStyle(node).lineHeight) / 2)
    return { first, all: at(box.top + 2) && at(box.bottom - 2) }
  })()`)

const said = (page, selector) =>
  page.waitFor(`document.querySelector('${selector}')?.textContent && !document.querySelector('${selector}').hidden`, {
    ms: 9000,
    what: 'the reason'
  })

/**
 * Types `keys` to a Space whose input answers too late, then hands back and is refused. The line about
 * lost typing comes with the reason when more waits behind the first key, and after it when not.
 */
async function handBackFails(page, { keys, late, why = WHY }) {
  await control(page)
  await fail(page, { 'lease.handBack': 0, 'viewer.input': late }, why)
  for (const key of keys) await page.act({ type: key })
  await press(page, `document.querySelector('.pk-hand-back')`)
  await page.act({ type: 'hi' })
  await press(page, SEND)
  await said(page, IN_NOTE)
  await page.waitFor(`document.querySelector('.pk-input-error').hidden === false`, { ms: 9000, what: 'the lost line' })
  await sleep(200)
}

const ORDERS = { 'the lost line with it': { keys: 'abc', late: 20_000 }, 'the lost line after it': { keys: 'a', late: 2600 } }

for (const [width, height] of [[400, 400], [400, 500], [700, 400]]) {
  for (const scenario of REQUESTS) {
    for (const [order, typing] of Object.entries(ORDERS)) {
      const name = `why a hand back failed is in view, ${order} (${width}x${height}, ${scenario})`
      check(name, { page: 'tab', width, height, scenario }, async (page) => {
        await handBackFails(page, typing)
        assert.deepEqual(await seen(page, IN_NOTE), { first: true, all: true })
        assert.equal((await seen(page, '.pk-input-error')).first, true, 'and what was lost')
      })
    }
  }
}

check('a long reason a short strip cannot hold shows its first line (400x300)', { page: 'tab', width: 400, height: 300, scenario: 'long-reason' }, async (page) => {
  await handBackFails(page, { keys: 'a', late: 500, why: LONG_WHY })
  assert.equal((await seen(page, IN_NOTE)).first, true)
})

for (const [width, height] of [[400, 300], [400, 400], [400, 500]]) {
  for (const scenario of REQUESTS) {
    for (const [length, why] of [['', WHY], [', a long reason', LONG_WHY]]) {
      const name = `why Take Control was refused is in view (${width}x${height}, ${scenario}${length})`
      check(name, { page: 'tab', width, height, scenario }, async (page) => {
        await page.waitFor(LIVE)
        await fail(page, { 'lease.take': 0 }, why)
        await press(page, `document.querySelector('.pk-take')`)
        await said(page, IN_STRIP)
        await sleep(200)
        const found = await seen(page, IN_STRIP)
        assert.equal(found.first, true)
        if (why === WHY) assert.equal(found.all, true)
      })
    }
  }
}

check('a late failed hand back leaves in view the name being typed in the sidebar (280x400)', { width: 280, height: 400, scenario: 'status-running' }, async (page) => {
  await control(page)
  await fail(page, { 'lease.handBack': 2500 })
  await press(page, `document.querySelector('.pk-hand-back')`)
  await page.act({ type: 'hi' })
  await press(page, SEND)
  await click(page, '.pk-new', 'New computer')
  await page.waitFor(`document.activeElement.id === 'pk-new-name'`)
  await page.act({ type: 'web' })
  await said(page, IN_NOTE)
  await sleep(200)
  const [id, top, bottom, height] = await page.evaluate(`(() => {
    const box = document.activeElement.getBoundingClientRect()
    return [document.activeElement.id, box.top, box.bottom, innerHeight]
  })()`)
  assert.equal(id, 'pk-new-name')
  assert.ok(top >= 0 && bottom <= height, `the field is at ${top} to ${bottom} of ${height}`)
})

const CANCEL = `[...document.querySelectorAll('.pk-note button')].find((b) => b.textContent === 'Cancel')`
const OPEN = `document.querySelector('.pk-hand-back')`

for (const scenario of REQUESTS) {
  const name = `a note reopened after a failed hand back shows the top of its box (400x350, ${scenario})`
  check(name, { page: 'tab', width: 400, height: 350, scenario }, async (page) => {
    await control(page)
    await fail(page, { 'lease.handBack': 0 })
    await press(page, OPEN)
    await page.act({ type: 'hi' })
    await press(page, SEND)
    await said(page, IN_NOTE)
    await press(page, CANCEL)
    await press(page, OPEN)
    await sleep(200)
    assert.equal((await seen(page, '.pk-note textarea')).first, true, 'the top of the box is under the header')
  })
}
