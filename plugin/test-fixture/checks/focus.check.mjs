// Where the focus goes when the answer to Take Control or a hand back comes after its Snapshot.
// What is typed next must never press Take Control or reach the computer by surprise.

import assert from 'node:assert/strict'
import { setTimeout as sleep } from 'node:timers/promises'
import { check, YOURS, LIVE, HELD, reads, count, control, sent, short } from './harness.mjs'
import { click, scenario } from './sidebar-steps.mjs'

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
const onBody = (page) => page.evaluate('document.activeElement === document.body')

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

/** Take Control asked by `press`, its Snapshot here and its answer not. */
async function taken(page, press) {
  await page.waitFor(LIVE)
  await late(page, 'lease.take')
  await press(page)
  await reads(page, '.pk-strip-text', YOURS)
}

const byClick = (target) => (page) => page.act({ click: target })
const byKey = (target, key) => async (page) => {
  await page.evaluate(`document.querySelector('${target}').focus()`)
  await page.act({ key })
}
// What a screen reader sends: a click with no press and no focus.
const byReader = (target) => (page) => page.evaluate(`document.querySelector('${target}').click()`)

/** Into the new computer's name and out again, onto nothing. */
async function visitField(page) {
  await click(page, '.pk-new', 'New computer')
  await page.waitFor(`document.activeElement.id === 'pk-new-name'`)
  await page.evaluate(`document.activeElement.blur()`)
}
const leave = async (page) => {
  await page.waitFor(HELD)
  await page.act({ key: 'Control+Alt' })
}

for (const [how, press] of [['the picture', byClick('.pk-canvas')], ['the button', byClick('.pk-take')]]) {
  for (const [went, away] of [['into a field and out', visitField], ...(how === 'the picture' ? [['out with Control+Option', leave]] : [])]) {
    check(`Take Control by ${how}, gone ${went} before the answer, leaves the focus where it is`, {}, async (page) => {
      await taken(page, press)
      await away(page)
      assert.equal(await onBody(page), true, 'on nothing')
      await page.clearCalls()
      await answer(page)
      assert.equal(await onBody(page), true, 'still on nothing')
      await page.act({ type: 'a' })
      await sleep(600)
      assert.deepEqual(await keys(page), [])
    })
  }
}

for (const [how, press] of [
  ['a click on the button', byClick('.pk-take')],
  ['Enter on the button', byKey('.pk-take', 'Enter')],
  ['Space on the button', byKey('.pk-take', ' ')],
  ['a screen reader on the button', byReader('.pk-take')],
  ['a click on the picture', byClick('.pk-canvas')],
  ['Enter on the picture', byKey('.pk-canvas', 'Enter')],
  ['a screen reader on the picture', byReader('.pk-canvas')]
]) {
  check(`Take Control by ${how}, answered after its Snapshot, gives the picture the keys`, {}, async (page) => {
    await taken(page, press)
    await page.clearCalls()
    await answer(page)
    await page.waitFor(HELD)
    await page.act({ type: 'a' })
    await sleep(600)
    assert.deepEqual(await keys(page), ['KeyA+', 'KeyA-'])
  })
}

// A screen reader presses the button without the focus leaving the field being typed in.
check('Take Control by a screen reader while typing in New computer leaves the field the keys', {}, async (page) => {
  await page.waitFor(LIVE)
  await click(page, '.pk-new', 'New computer')
  await page.waitFor(`document.activeElement.id === 'pk-new-name'`)
  await page.act({ type: 'my' })
  await taken(page, byReader('.pk-take'))
  await page.clearCalls()
  await answer(page)
  await page.act({ type: 'box' })
  await sleep(600)
  assert.equal(await page.evaluate('document.activeElement.value'), 'mybox')
  assert.deepEqual(await keys(page), [])
})
