// What stops while pasokon is not ready: input that was going, and Take Control.

import assert from 'node:assert/strict'
import { setTimeout as sleep } from 'node:timers/promises'
import { at, check, control, count, focusIsCanvas, HELD, picture, reads, sent, short, until, YOURS } from './harness.mjs'
import { choose, listed, open, press, questionShown, row } from './tab-page.mjs'

const BLOCKED = "pasokon isn't ready yet"
const NOT_READY = "pasokon isn't ready"

/** Only pasokon's health changes, to that scenario's: the lease and the viewer stay. */
const health = (page, like) => page.act({ fixture: { name: 'fixture.act', input: { do: 'health', like } } })
const went = async (page) => sent(await page.calls()).map(short)
const inDocument = (selector) => `document.querySelector('${selector}')`
const off = (page, selector) => page.evaluate(`${inDocument(selector)}.getAttribute('aria-disabled')`)

/** In control with C held, which has arrived; then pasokon stops being ready. */
async function blockedWhileHolding(page) {
  await control(page)
  await page.act({ down: 'c' })
  await until('the press to go', async () => (await went(page)).includes('KeyC+'))
  await page.clearCalls()
  await health(page, 'not-ready')
  await reads(page, '.pk-overlay-text', BLOCKED)
  await until('the release', async () => (await went(page)).length > 0)
  await sleep(200)
  assert.deepEqual(await went(page), ['KeyC-'])
  await page.clearCalls()
  await page.act({ up: 'c' })
}

check('pasokon stops being ready with a key held: it is let go, nothing more goes, and Hand Back works', { page: 'tab' }, async (page) => {
  await blockedWhileHolding(page)
  assert.equal(await focusIsCanvas(page), true, 'the keys below go to the picture')
  await page.act({ key: 'a' })
  await page.act({ click: at(await picture(page), 0.5, 0.25) })
  for (const group of ['Send keys', 'Clipboard']) {
    await open(page, group)
    const items = await listed(page)
    assert.deepEqual([...new Set(items.map(([, why, disabled]) => `${why}, ${disabled}`))], [`${NOT_READY}, true`], group)
    await press(page, row(items[0][0]))
    await page.act({ key: 'Escape' })
  }
  await sleep(500)
  const calls = await page.calls()
  assert.deepEqual(await went(page), [])
  assert.equal(count(calls, 'clipboard.send') + count(calls, 'clipboard.fetch') + count(calls, 'lease.take'), 0)
  await press(page, inDocument('.pk-hand-back'))
  await press(page, inDocument('.pk-send'))
  await page.waitFor(`${inDocument('.pk-strip-text')}.textContent !== ${JSON.stringify(YOURS)}`)
  assert.equal(count(await page.calls(), 'lease.handBack'), 1)
})

check('typing that waits is never sent once pasokon stops being ready, and is said to be lost', { page: 'tab' }, async (page) => {
  await control(page)
  await page.act({ hold: 'viewer.input' }) // what is typed next waits behind the first press
  await page.act({ key: 'a' })
  await page.act({ key: 'b' })
  await health(page, 'not-ready')
  await reads(page, '.pk-overlay-text', BLOCKED)
  await page.act({ release: 'viewer.input' })
  await reads(page, '.pk-input-error', 'Something went wrong with this computer.')
  await sleep(300)
  const [first, ...after] = await went(page)
  assert.equal(first, 'KeyA+', 'it left while pasokon was ready')
  assert.deepEqual(after, ['KeyA-'])
})

check('pasokon stops being ready while More asks: the question goes, and every item is off', { page: 'tab' }, async (page) => {
  await control(page)
  await choose(page, 'More', 'Reset…')
  await health(page, 'not-ready')
  await until('the withdrawal', async () => !(await questionShown(page)))
  await open(page, 'More')
  assert.deepEqual([...new Set((await listed(page)).map(([, why, disabled]) => `${why}, ${disabled}`))], [`${NOT_READY}, true`])
  assert.equal(count(await page.calls(), 'space.run'), 0)
})

check('pasokon is ready again: typing goes on without control being taken again', { page: 'tab' }, async (page) => {
  await blockedWhileHolding(page)
  await health(page, 'agent-working')
  await page.waitFor(HELD, { what: 'control again' })
  await page.act({ key: 'a' })
  await until('the typing', async () => (await went(page)).length >= 2)
  assert.deepEqual(await went(page), ['KeyA+', 'KeyA-'])
  assert.equal(count(await page.calls(), 'lease.take'), 0)
})

for (const surface of ['panel', 'tab']) {
  check(`Take Control is disabled while pasokon is not ready, Hand Back is not (${surface})`, { page: surface, scenario: 'agent-asks' }, async (page) => {
    await reads(page, '.pk-take', 'Take Control')
    await health(page, 'not-ready')
    await page.waitFor(`${inDocument('.pk-take')}.getAttribute('aria-disabled') === 'true'`)
    await press(page, inDocument('.pk-take'))
    await sleep(300)
    assert.equal(count(await page.calls(), 'lease.take'), 0)
    assert.equal(await off(page, '.pk-hand-back'), 'false')
    await health(page, 'agent-working')
    await page.waitFor(`${inDocument('.pk-take')}.getAttribute('aria-disabled') === 'false'`)
    await health(page, 'not-ready')
    await press(page, inDocument('.pk-hand-back'))
    await press(page, inDocument('.pk-send'))
    await until('the hand back', async () => count(await page.calls(), 'lease.handBack') === 1)
  })
}
