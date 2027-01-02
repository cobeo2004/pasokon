// Chrome's Undo and the secret fields: what was typed and deleted in one form is not in the next.
// Every value is made up.

import assert from 'node:assert/strict'
import { check } from './harness.mjs'

const button = (name) =>
  `[...document.querySelectorAll('button')].find((n) => n.getClientRects().length && (n.getAttribute('aria-label') ?? n.textContent) === ${JSON.stringify(name)})`

async function press(page, name) {
  await page.waitFor(`Boolean(${button(name)})`, { what: name })
  await page.evaluate(`(() => { const n = ${button(name)}; n.focus(); n.click() })()`)
}

const undo = (page) => page.evaluate(`document.execCommand('undo')`)
const empty = (page) => page.evaluate(`document.querySelector('#pk-cred-password').value === ''`)

check('credentials: Undo gives nothing that was typed in another form', { scenario: 'vault-some' }, async (page) => {
  await page.waitFor(`document.querySelector('.pk-credentials-open')?.getClientRects().length > 0`)
  await press(page, 'Credentials')
  await press(page, 'New credential')
  await page.evaluate(`document.querySelector('#pk-cred-password').focus()`)
  await page.act({ type: 'made-up-wrong' })
  await page.evaluate(`document.querySelector('#pk-cred-password').select()`)
  await page.act({ key: 'Backspace' })
  await undo(page)
  assert.equal(await empty(page), false, 'Undo works here')
  await page.evaluate(`document.querySelector('#pk-cred-password').select()`)
  await page.act({ key: 'Backspace' })
  await press(page, 'Cancel')
  await press(page, 'Edit Staging login')
  for (const id of ['name', 'password']) {
    await page.evaluate(`document.querySelector('#pk-cred-${id}').focus()`)
    for (let i = 0; i < 6; i++) {
      await undo(page)
      assert.equal(await empty(page), true, `undo ${i + 1} in ${id}`)
    }
  }
})
