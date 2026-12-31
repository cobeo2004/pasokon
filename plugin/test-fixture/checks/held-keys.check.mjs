// A key held down on a button: it acts once, and never on a computer that came after it went down.

import assert from 'node:assert/strict'
import { setTimeout as sleep } from 'node:timers/promises'
import { check, LIVE, reads, shown, textOf } from './harness.mjs'

const one = (selector) => `document.querySelector('${selector}')`
const overPicture = (label) => `[...document.querySelectorAll('.pk-overlay button')].find((b) => b.textContent === '${label}')`
const item = (label) => `[...document.querySelectorAll('.pk-menu-item')].find((n) => n.firstElementChild.textContent === '${label}')`
const MORE = one('.pk-menu > button')

/** Puts the focus on what `find` names, once it is on show, and counts its clicks from here. */
async function focusOn(page, find) {
  await page.waitFor(`Boolean((${find})?.getClientRects().length)`, { what: find })
  await page.evaluate(`window.clicks = 0; (${find}).focus(); (${find}).addEventListener('click', () => window.clicks++)`)
  await page.clearCalls()
}

async function tap(page, key) {
  await page.act({ down: key })
  await page.act({ up: key })
  await sleep(300)
}

/** What a key held down goes on sending. */
async function repeats(page, key) {
  for (let i = 0; i < 6; i++) await page.act({ repeat: key })
}

/** Each thing asked of a computer, and of which. */
const asked = async (page) =>
  (await page.calls())
    .filter((call) => ['lease.take', 'space.run', 'tab.open'].includes(call.name))
    .map((call) => [call.name, call.input.spaceId])

check('Enter held on Show shows one computer, not the next one too', { scenario: 'two-ask' }, async (page) => {
  await page.waitFor(LIVE)
  await focusOn(page, one('.pk-needs button'))
  await page.act({ down: 'Enter' })
  await repeats(page, 'Enter')
  await page.act({ up: 'Enter' })
  await sleep(400)
  assert.equal(await textOf(page, '.pk-heading'), 'docs')
  const opened = (await page.calls()).filter((call) => call.name === 'viewer.open').map((call) => call.input.spaceId)
  assert.deepEqual(opened, ['docs'])
  // Each fresh press still brings the next.
  await tap(page, 'Enter')
  await reads(page, '.pk-heading', 'Research bot')
  await focusOn(page, one('.pk-needs button'))
  await tap(page, ' ')
  await reads(page, '.pk-heading', 'docs')
})

/** [button, scenario, the button, the scenario that shows Research bot instead, what it asks] */
const BUTTONS = [
  ['Take Control', 'agent-working', one('.pk-take'), 'unknown-space', 'lease.take'],
  ['Resume', 'status-suspended-idle', overPicture('Resume'), 'bot-suspended', 'space.run'],
  ['Open Full Tab', 'agent-working', one('.pk-open-tab'), 'unknown-space', 'tab.open']
]

const toBot = async (page, name) => {
  await page.act({ fixture: { name: 'fixture.set', input: { name } } })
  await reads(page, '.pk-heading', 'Research bot')
  await sleep(300)
}

for (const [name, from, find, to, call] of BUTTONS) {
  check(`Space held on ${name} while the computer changes asks nothing`, { scenario: from }, async (page) => {
    await focusOn(page, find)
    await page.act({ down: ' ' })
    await toBot(page, to)
    await page.act({ up: ' ' })
    await sleep(400)
    assert.equal(await page.evaluate('window.clicks'), 0, 'the focus had left the button')
    assert.deepEqual(await asked(page), [])
    await tap(page, ' ')
    assert.deepEqual(await asked(page), [], 'a fresh Space, on the new name')
    await focusOn(page, find)
    await tap(page, ' ')
    assert.deepEqual(await asked(page), [[call, 'bot']], 'a fresh Space, once the person is back on the button')
  })

  // Enter clicks on the way down, while app is still there: that one is meant.
  check(`Enter held on ${name} while the computer changes asks nothing of the new one`, { scenario: from }, async (page) => {
    await focusOn(page, find)
    await page.act({ down: 'Enter' })
    await page.act({ repeat: 'Enter' })
    await toBot(page, to)
    await repeats(page, 'Enter')
    await page.act({ up: 'Enter' })
    await sleep(400)
    assert.deepEqual(await asked(page), [[call, 'app']])
    await focusOn(page, find)
    await tap(page, 'Enter')
    assert.deepEqual(await asked(page), [[call, 'bot']], 'a fresh Enter')
  })
}

check('Enter held on More opens the menu and runs nothing in it', { scenario: 'agent-working' }, async (page) => {
  await page.waitFor(LIVE)
  await focusOn(page, MORE)
  await page.act({ down: 'Enter' })
  await sleep(600) // the viewer's address arrives, and the first item, which has the focus, comes on
  await repeats(page, 'Enter')
  await page.act({ up: 'Enter' })
  await sleep(300)
  assert.equal(await shown(page, '.pk-menu-list'), true)
  assert.deepEqual(await asked(page), [])
  assert.deepEqual(page.orcaCalls, [])
  for (const key of ['Enter', ' ']) {
    await page.act({ key: 'Escape' })
    assert.equal(await shown(page, '.pk-menu-list'), false)
    await tap(page, key)
    assert.equal(await shown(page, '.pk-menu-list'), true, `a fresh ${key === ' ' ? 'Space' : key}`)
  }
})

check('Enter held on Stop… asks, and the question stays', { scenario: 'agent-working' }, async (page) => {
  const question = '.pk-actions-box .pk-confirm'
  const openOnStop = async (key) => {
    await focusOn(page, MORE)
    await tap(page, 'Enter')
    await focusOn(page, item('Stop…'))
    await page.act({ down: key })
  }
  await page.waitFor(LIVE)
  await openOnStop('Enter')
  await repeats(page, 'Enter')
  await page.act({ up: 'Enter' })
  await sleep(300)
  assert.equal(await shown(page, question), true)
  assert.deepEqual(await asked(page), [])
  await tap(page, 'Enter') // Cancel has the focus
  assert.equal(await shown(page, question), false)
  await openOnStop(' ')
  await page.act({ up: ' ' })
  await sleep(300)
  assert.equal(await shown(page, question), true, 'a fresh Space')
})
