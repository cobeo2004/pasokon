// Two sidebars over one worker, as two Orca windows are: a credential saved in one is not saved over
// from the other's older form. Every value is made up.

import assert from 'node:assert/strict'
import { check } from './harness.mjs'

const CHANGED = 'This credential was changed somewhere else. Close this and open it again.'
const line = `document.querySelector('.pk-credential-form .pk-refused').textContent`
const saveOff = `document.querySelector('.pk-credential-form .pk-button--primary').getAttribute('aria-disabled') === 'true'`

async function editStaging(page) {
  await page.act({ click: '.pk-credentials-open' })
  await page.waitFor(`document.querySelector('.pk-credential-name') !== null`)
  await page.act({ click: '[aria-label="Edit Staging login"]' })
  await page.waitFor(`document.querySelector('#pk-cred-name')?.getClientRects().length > 0`)
}

check('credentials: a save in one window turns Save off in another window\'s older form', { scenario: 'vault-some' }, async (first, beside) => {
  await editStaging(first)
  const second = await beside()
  await editStaging(second)
  assert.equal(await first.evaluate(line), '')

  await second.act({ click: '#pk-cred-notes' })
  await second.act({ type: 'made-up note from the second window' })
  await second.act({ click: '.pk-credential-form .pk-button--primary' })
  await second.waitFor(`document.querySelector('.pk-news').textContent === 'Staging login saved'`, { what: 'its own save' })

  await first.waitFor(`${line} === ${JSON.stringify(CHANGED)}`, { what: 'the change to be said' })
  assert.equal(await first.evaluate(saveOff), true)
  await first.clearCalls()
  await first.act({ click: '.pk-credential-form .pk-button--primary' })
  await first.act({ wait: 300 })
  assert.equal((await first.calls()).some((c) => c.name === 'credential.save'), false)
})
