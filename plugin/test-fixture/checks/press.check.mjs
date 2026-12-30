// A press that begins on one computer never acts on another, and the same buttons still work.

import assert from 'node:assert/strict'
import { setTimeout as sleep } from 'node:timers/promises'
import { check, LIVE, count, reads, shown, textOf, until } from './harness.mjs'

const scenario = (name) => ({ fixture: { name: 'fixture.set', input: { name } } })
const one = (selector) => `document.querySelector('${selector}')`
const overPicture = (label) => `[...document.querySelectorAll('.pk-overlay button')].find((b) => b.textContent === '${label}')`

/** The middle of what the expression `find` names, once there is such a thing on show. */
async function middle(page, find) {
  await page.waitFor(`Boolean((${find})?.getClientRects().length)`, { what: find })
  return page.evaluate(`(() => { const box = (${find}).getBoundingClientRect()
    return [box.x + box.width / 2, box.y + box.height / 2] })()`)
}

/** Presses on `find`, lets the computers change under the pointer, and lets go on the same spot. */
async function pressedAcross(page, find, change) {
  const at = await middle(page, find)
  await page.evaluate(`window.clicks = 0; (${find}).addEventListener('click', () => window.clicks++)`)
  await page.clearCalls()
  await page.act({ mousedown: at })
  await change()
  await page.act({ mouseup: at })
  // Or the check would pass with nothing having been pressed.
  assert.equal(await page.evaluate('window.clicks'), 1, 'the click reached the same button')
  await sleep(400)
  return page.calls()
}

/** To `name`, which shows Research bot in the place of app. */
const toBot = (page, name) => async () => {
  await page.act(scenario(name))
  await reads(page, '.pk-heading', 'Research bot')
}

check('a press on app’s picture, let go on another’s, takes nothing', { scenario: 'agent-working' }, async (page) => {
  await page.waitFor(LIVE)
  const change = async () => {
    await toBot(page, 'unknown-space')()
    await page.waitFor(LIVE)
  }
  const calls = await pressedAcross(page, one('.pk-canvas'), change)
  assert.equal(count(calls, 'lease.take'), 0)
})

check('a press on Take Control that the shown computer leaves takes nothing', { scenario: 'agent-working' }, async (page) => {
  await page.waitFor(LIVE)
  const calls = await pressedAcross(page, one('.pk-take'), toBot(page, 'unknown-space'))
  assert.equal(count(calls, 'lease.take'), 0)
})

check('a press on Resume over the picture that the shown computer leaves resumes nothing', { scenario: 'status-suspended-idle' }, async (page) => {
  const calls = await pressedAcross(page, overPicture('Resume'), toBot(page, 'bot-suspended'))
  assert.equal(count(calls, 'space.run'), 0)
})

check('a press on Open Full Tab that the shown computer leaves opens nothing', { scenario: 'agent-working' }, async (page) => {
  await page.waitFor(LIVE)
  const calls = await pressedAcross(page, one('.pk-open-tab'), toBot(page, 'unknown-space'))
  assert.equal(count(calls, 'tab.open'), 0)
})

check('a press on Show while the row comes to name another shows nothing', { scenario: 'two-ask' }, async (page) => {
  await page.waitFor(LIVE)
  const calls = await pressedAcross(page, one('.pk-needs button'), async () => {
    await page.act({ fixture: { name: 'lease.take', input: { spaceId: 'docs' } } })
    await reads(page, '.pk-needs-text', 'Research bot needs you')
  })
  assert.equal(count(calls, 'viewer.open'), 0)
  assert.equal(await textOf(page, '.pk-heading'), 'app')
})

check('a press on Hand Back while the lease moves opens no note', { scenario: 'lease-asks' }, async (page) => {
  await page.waitFor(LIVE)
  await pressedAcross(page, one('.pk-hand-back'), async () => {
    await page.act(scenario('lease-asks-again'))
    await sleep(300)
  })
  assert.equal(await shown(page, '.pk-note'), false)
})

const sends = (name) => (page) => until(`${name} to be sent`, async () => count(await page.calls(), name) === 1)

/** [button, scenario, the button, what shows that it worked] */
const BUTTONS = [
  ['Show', 'another-asks', one('.pk-needs button'), (page) => reads(page, '.pk-heading', 'docs')],
  ['Take Control', 'agent-working', one('.pk-take'), sends('lease.take')],
  ['Resume over the picture', 'status-suspended-idle', overPicture('Resume'), sends('space.run')],
  ['Open Full Tab', 'agent-working', one('.pk-open-tab'), sends('tab.open')],
  ['Hand Back', 'human-in-control', one('.pk-hand-back'), (page) => page.waitFor(`!${one('.pk-note')}.hidden`)]
]

for (const [name, at, find, worked] of BUTTONS) {
  check(`${name} works with a plain click`, { scenario: at }, async (page) => {
    const spot = await middle(page, find)
    await page.clearCalls()
    await page.act({ click: spot })
    await worked(page)
  })

  check(`${name} works from the keyboard`, { scenario: at }, async (page) => {
    await middle(page, find)
    await page.clearCalls()
    await page.evaluate(`(${find}).focus()`)
    await page.act({ key: 'Enter' })
    await worked(page)
  })
}
