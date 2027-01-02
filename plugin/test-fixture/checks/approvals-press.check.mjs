// Presses near the approval card that were meant for something else: the second click of a
// double-click once the card is gone, a button that scrolling brought, and a save that came late.

import assert from 'node:assert/strict'
import { check } from './harness.mjs'

const CARD = `document.querySelector('.pk-approval')`
const SHOWN = `Boolean(${CARD}?.getClientRects().length)`
const button = (label) =>
  `[...document.querySelectorAll('.pk-approval button')].find((b) => b.textContent === ${JSON.stringify(label)} && b.getClientRects().length)`
const ready = async (page) => {
  await page.waitFor(SHOWN, { what: 'the card' })
  await page.act({ wait: 1100 })
}
const middle = (page, label) =>
  page.evaluate(`(() => {
    const box = ${button(label)}.getBoundingClientRect()
    return [box.x + box.width / 2, box.y + box.height / 2]
  })()`)
const sent = async (page, name) => (await page.calls()).filter((call) => call.name === name).length

for (const page_ of ['panel', 'tab']) {
  for (const label of ['Deny', 'Allow once']) {
    check(`approvals, ${page_}: a double-click on ${label} takes no control`, { page: page_, scenario: 'approval-login' }, async (page) => {
      await ready(page)
      const at = await middle(page, label)
      await page.act({ click: at })
      await page.waitFor(`!(${SHOWN})`)
      assert.equal(await page.evaluate(`document.elementFromPoint(${at}) !== null && !${CARD}?.contains(document.elementFromPoint(${at}))`), true)
      await page.act({ clickagain: at })
      await page.act({ wait: 300 })
      assert.deepEqual([await sent(page, 'credential.answer'), await sent(page, 'lease.take')], [1, 0])
    })
  }
}

check('approvals, tab: Allow once brought under the pointer by scrolling is not pressed at once', { page: 'tab', scenario: 'approval-long-command', width: 900, height: 260 }, async (page) => {
  await ready(page)
  await page.evaluate(`${button('Show all')}.click()`)
  await page.act({ wait: 1100 })
  const before = await middle(page, 'Allow once')
  await page.evaluate(`${button('Allow once')}.scrollIntoView({ block: 'nearest' })`)
  await page.evaluate(`new Promise((go) => requestAnimationFrame(() => requestAnimationFrame(go)))`)
  const at = await middle(page, 'Allow once')
  assert.notDeepEqual(at, before, 'it moved')
  await page.act({ click: at })
  await page.act({ wait: 300 })
  assert.equal(await sent(page, 'credential.answer'), 0)
  await page.act({ wait: 1100 })
  await page.act({ click: at })
  await page.waitFor(`!(${SHOWN})`)
  assert.equal(await sent(page, 'credential.answer'), 1)
})

check('a save over a newer one is not sent, though the newer one has not been shown yet', { scenario: 'vault-some' }, async (first, beside) => {
  const edit = async (page) => {
    await page.act({ click: '.pk-credentials-open' })
    await page.waitFor(`document.querySelector('.pk-credential-name') !== null`)
    await page.act({ click: '[aria-label="Edit Staging login"]' })
    await page.waitFor(`document.querySelector('#pk-cred-name')?.getClientRects().length > 0`)
    await page.act({ click: '#pk-cred-notes' })
  }
  const SAVE = '.pk-credential-form .pk-button--primary'
  await edit(first)
  const second = await beside()
  await edit(second)
  await first.act({ type: 'first' })
  await first.act({ hold: 'credential.list' })
  await second.act({ type: 'second' })
  await second.act({ click: SAVE })
  await second.waitFor(`document.querySelector('.pk-news').textContent === 'Staging login saved'`)
  await first.act({ click: SAVE })
  await first.act({ wait: 300 })
  await first.act({ release: 'credential.list' })
  await first.waitFor(`document.querySelector('.pk-credential-form .pk-refused').textContent !== ''`)
  // The calls of both windows are counted together: only the second one's.
  assert.equal(await sent(first, 'credential.save'), 1)
})
