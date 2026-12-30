// What a key held down can do as the page changes under it, beyond what held-keys.check.mjs covers.

import assert from 'node:assert/strict'
import { setTimeout as sleep } from 'node:timers/promises'
import { check, LIVE, reads, textOf } from './harness.mjs'

const set = (name) => ({ fixture: { name: 'fixture.set', input: { name } } })
const NOTE = '.pk-note textarea'
const note = (page) => page.evaluate(`document.querySelector('${NOTE}').value`)
const focus = (page, find) => page.evaluate(`(${find}).focus()`)
const one = (selector) => `document.querySelector('${selector}')`

const asked = async (page) =>
  (await page.calls())
    .filter((call) => ['lease.take', 'lease.handBack', 'space.run', 'tab.open'].includes(call.name))
    .map((call) => [call.name, call.input.spaceId])

async function openNote(page) {
  await page.waitFor(LIVE)
  await page.act({ click: '.pk-hand-back' })
  await page.waitFor(`!document.querySelector('.pk-note').hidden`)
}

for (const [name, button] of [['Cancel', '.pk-note .pk-button:not(.pk-send)'], ['Send', '.pk-note .pk-send']]) {
  check(`Space held on the note's ${name} as the note closes presses nothing else`, { scenario: 'human-in-control' }, async (page) => {
    await openNote(page)
    await focus(page, one(button))
    await page.clearCalls()
    await page.act({ down: ' ' })
    await page.act({ repeat: ' ' })
    await page.act(set('agent-working')) // handed back elsewhere: the note closes, and Take Control takes the focus
    await page.waitFor(`document.querySelector('.pk-note').hidden`)
    for (let i = 0; i < 3; i++) await page.act({ repeat: ' ' })
    await page.act({ up: ' ' })
    await sleep(400)
    assert.deepEqual(await asked(page), [])
  })
}

check('a pointer press is not taken over by a Space that goes down during it', { scenario: 'agent-working' }, async (page) => {
  await page.waitFor(LIVE)
  const at = await page.evaluate(`(() => { const r = document.querySelector('.pk-open-tab').getBoundingClientRect()
    return [r.x + r.width / 2, r.y + r.height / 2] })()`)
  await page.clearCalls()
  await page.act({ mousedown: at }) // on app
  await page.act(set('unknown-space'))
  await reads(page, '.pk-heading', 'Research bot')
  await page.act({ down: ' ' })
  await page.act({ mouseup: at })
  await sleep(300)
  assert.deepEqual(await asked(page), [], 'the pointer began on app')
  await page.act({ up: ' ' })
  await sleep(300)
  assert.deepEqual((await asked(page)).filter(([, id]) => id !== 'bot'), [], 'nothing for app')
})

check('a press with no press before it works on a button that went and came back while Space was held', { scenario: 'status-suspended-idle' }, async (page) => {
  const resume = `[...document.querySelectorAll('.pk-overlay button')].find((b) => b.textContent === 'Resume')`
  await page.waitFor(`Boolean(${resume})`)
  await page.evaluate(`(${resume}).focus()`)
  await page.act({ down: ' ' })
  await page.act(set('status-running'))
  await sleep(500)
  await page.act({ up: ' ' })
  await page.act(set('bot-suspended'))
  await page.waitFor(`Boolean((${resume})?.getClientRects().length)`)
  await sleep(300)
  await page.clearCalls()
  await page.evaluate(`(${resume}).click()`) // as a screen reader does
  await sleep(300)
  assert.deepEqual(await asked(page), [['space.run', 'bot']])
})

check('Enter held on Hand Back types nothing into the note, and a fresh Enter does', { scenario: 'human-in-control' }, async (page) => {
  await page.waitFor(LIVE)
  await focus(page, one('.pk-hand-back'))
  await page.act({ down: 'Enter' })
  for (let i = 0; i < 4; i++) await page.act({ repeat: 'Enter' })
  await page.act({ up: 'Enter' })
  await sleep(200)
  assert.equal(await page.evaluate(`document.activeElement === ${one(NOTE)}`), true)
  assert.equal(await note(page), '')
  await page.act({ down: 'Enter' })
  for (let i = 0; i < 2; i++) await page.act({ repeat: 'Enter' })
  await page.act({ up: 'Enter' })
  assert.equal(await note(page), '\n\n\n', 'a fresh Enter held types as it goes')
  assert.equal(await textOf(page, '.pk-note .pk-send'), 'Hand Back to Agent')
  assert.deepEqual(await asked(page), [])
})
