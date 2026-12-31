// Where the focus goes when the answer to a hand back comes after its Snapshot. What is typed next
// must never press Take Control or reach the computer by surprise.

import assert from 'node:assert/strict'
import { setTimeout as sleep } from 'node:timers/promises'
import { check, reads, count, control, sent, short } from './harness.mjs'
import { scenario } from './sidebar-steps.mjs'

/** Lets `name` reach the worker, so its Snapshot arrives, and keeps the answer until `answer`. */
const late = (page, name) =>
  page.evaluate(`(() => {
    const plugin = window.orca.plugin
    const real = plugin.request
    const gate = new Promise((done) => (window.__answer = done))
    plugin.request = (asked, input, options) =>
      asked === '${name}' ? real(asked, input, options).then((answer) => gate.then(() => answer)) : real(asked, input, options)
  })()`)

const answer = async (page) => {
  await page.evaluate('window.__answer()')
  await sleep(200)
}

const keys = async (page) => sent(await page.calls()).filter((event) => event.kind === 'key').map(short)
const onWords = (page) => page.evaluate(`document.activeElement.className === 'pk-strip-text'`)

/** A note sent with Command+Enter, its Snapshot here and its answer not. */
async function sendNote(page) {
  await page.act({ click: '.pk-hand-back' })
  await page.act({ type: 'hi' })
  await late(page, 'lease.handBack')
  await page.clearCalls()
  await page.act({ key: 'Meta+Enter' })
  await page.waitFor(`document.querySelector('.pk-note').hidden`, { what: 'the note to close' })
}

/** Nothing was taken, nothing reached the computer and the focus is on the strip's words. */
async function pressedNothing(page) {
  await sleep(600)
  assert.equal(count(await page.calls(), 'lease.take'), 0)
  assert.deepEqual(await keys(page), [])
  assert.equal(await onWords(page), true, 'the focus is on the words')
}

for (const [what, typing] of [
  ['a space and letters', [{ type: ' more text' }]],
  ['letters and Enter', [{ type: 'more' }, { key: 'Enter' }, { type: 'text' }]]
]) {
  check(`typing on after Command+Enter, ${what}, presses nothing`, {}, async (page) => {
    await control(page)
    await sendNote(page)
    assert.equal(await onWords(page), true, 'while the answer is awaited')
    await answer(page)
    for (const step of typing) await page.act(step)
    await pressedNothing(page)
  })
}

check('a hand back while another computer asks leaves a space off its Take Control', { scenario: 'another-asks' }, async (page) => {
  await control(page)
  // The person holds `app` as the focus moves to `docs`, whose agent asks.
  await page.act(scenario('control-while-docs-asks'))
  await sleep(1500)
  await reads(page, '.pk-heading', 'app')
  await sendNote(page)
  await reads(page, '.pk-heading', 'docs')
  assert.equal(await onWords(page), true, 'while the answer is awaited')
  await answer(page)
  await page.act({ type: ' more text' })
  await pressedNothing(page)
})
