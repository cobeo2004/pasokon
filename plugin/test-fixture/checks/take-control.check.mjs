// Taking control: what does it, what never does, and that the picture stays where it was.

import assert from 'node:assert/strict'
import { setTimeout as sleep } from 'node:timers/promises'
import { check, YOURS, LIVE, HELD, textOf, shown, reads, focusIsCanvas, count, picture, at, control, sent, short } from './harness.mjs'
import { click } from './sidebar-steps.mjs'

const HINT = "Agents can't click or type until you hand back. Press Control+Option to leave the desktop."

/** Where the canvas starts, and the top and height of whichever lease button is on show. */
const place = (page) =>
  page.evaluate(`(() => {
    const button = document.querySelector('.pk-take:not([hidden]), .pk-hand-back:not([hidden])').getBoundingClientRect()
    return { canvasTop: document.querySelector('.pk-canvas').getBoundingClientRect().top, buttonTop: button.top, buttonHeight: button.height }
  })()`)

async function tabToCanvas(page) {
  for (let presses = 0; !(await focusIsCanvas(page)); presses++) {
    if (presses > 6) throw new Error('Tab never reached the canvas.')
    await page.act({ key: 'Tab' })
  }
}

check('a click on the picture takes control, and no input is sent for it', {}, async (page) => {
  await page.waitFor(LIVE)
  await page.act({ hover: '.pk-canvas' })
  assert.equal(await page.evaluate(`getComputedStyle(document.querySelector('.pk-hint')).opacity`), '1', 'the hover hint')
  assert.equal(await shown(page, '.pk-leave'), false)
  await page.act({ click: '.pk-canvas' })
  await reads(page, '.pk-strip-text', YOURS)
  await page.waitFor(HELD)
  await sleep(600)
  const calls = await page.calls()
  assert.equal(count(calls, 'lease.take'), 1)
  assert.equal(count(calls, 'viewer.input'), 0)
  assert.equal(await textOf(page, '.pk-leave'), HINT)
})

check('hover, the wheel and Tab never take control', {}, async (page) => {
  await page.waitFor(LIVE)
  const rect = await picture(page)
  await page.act({ hover: at(rect, 0.5, 0.5) })
  await page.act({ wheel: [...at(rect, 0.5, 0.5), 0, 120] })
  await tabToCanvas(page)
  await page.act({ key: 'a' })
  await sleep(500)
  const calls = await page.calls()
  assert.equal(count(calls, 'lease.take'), 0)
  assert.equal(count(calls, 'viewer.input'), 0)
})

check('Enter on the focused canvas takes control and is not sent', {}, async (page) => {
  await page.waitFor(LIVE)
  await tabToCanvas(page)
  await page.act({ key: 'Enter' })
  await page.waitFor(HELD)
  await sleep(600)
  const calls = await page.calls()
  assert.equal(count(calls, 'lease.take'), 1)
  assert.equal(count(calls, 'viewer.input'), 0)
})

check('Taking control… shows until the answer comes', {}, async (page) => {
  await page.waitFor(LIVE)
  await page.act({ hold: 'lease.take' })
  const before = await picture(page)
  await page.act({ click: '.pk-take' })
  assert.equal(await textOf(page, '.pk-take'), 'Taking control…')
  assert.equal((await picture(page)).top, before.top, 'the picture does not move under the pointer')
  assert.equal(await page.evaluate(`document.querySelector('.pk-take').getAttribute('aria-disabled')`), 'true')
  await page.act({ click: '.pk-take' }) // a second press does nothing
  await page.act({ release: 'lease.take' })
  await page.waitFor(HELD)
  assert.equal(count(await page.calls(), 'lease.take'), 1)
})

for (const [scenario, from] of [['lease-agent-active', 'Claude is in control'], ['lease-agent-none', 'No agent active']]) {
  check(`at 280 px the picture stays put while control is taken from "${from}"`, { scenario, width: 280 }, async (page) => {
    await page.waitFor(LIVE)
    await reads(page, '.pk-strip-text', from)
    const before = await place(page)
    await page.act({ hold: 'lease.take' })
    await page.act({ click: '.pk-canvas' })
    await reads(page, '.pk-take', 'Taking control…')
    assert.deepEqual(await place(page), before, 'while the answer is awaited')
    await page.act({ release: 'lease.take' })
    await page.waitFor(HELD)
    await reads(page, '.pk-strip-text', YOURS)
    assert.deepEqual(await place(page), before, 'in control')
    assert.equal(await textOf(page, '[aria-live="polite"]'), "You're in control. Agents can't click or type until you hand back.")
  })
}

check('in the tab the picture keeps its place and size while control is taken', { page: 'tab' }, async (page) => {
  await page.waitFor(LIVE)
  const before = await picture(page)
  await page.act({ click: '.pk-canvas' })
  await page.waitFor(HELD)
  assert.deepEqual(await picture(page), before)
})

check('holding Enter on the Take Control button takes control once and types nothing', {}, async (page) => {
  await page.waitFor(LIVE)
  await page.evaluate(`document.querySelector('.pk-take').focus()`)
  await page.act({ down: 'Enter' })
  await page.waitFor(HELD)
  for (let i = 0; i < 3; i++) await page.act({ repeat: 'Enter' })
  await page.act({ up: 'Enter' })
  await sleep(600)
  const calls = await page.calls()
  assert.equal(count(calls, 'lease.take'), 1)
  assert.deepEqual(sent(calls).map(short), [])
})

// macOS gives no keyup for a key let go while Command is down, as with Command+Enter.
check('the Enter after the one that took control is sent, though the first was never let go', {}, async (page) => {
  await page.waitFor(LIVE)
  await tabToCanvas(page)
  await page.act({ down: 'Enter' })
  await page.waitFor(HELD)
  await page.act({ key: 'Enter' })
  await sleep(600)
  assert.deepEqual(sent(await page.calls()).map(short), ['Enter+', 'Enter-'])
})

check('a press that begins beside the picture does not take control', { page: 'tab', width: 1280, height: 500 }, async (page) => {
  await page.waitFor(LIVE)
  const rect = await picture(page)
  const beside = [rect.box.left + 5, rect.top + 50]
  assert.ok(beside[0] < rect.left, 'the check needs a strip beside the picture')
  await page.act({ drag: [...beside, ...at(rect, 0.2, 0.2)] })
  await sleep(300)
  assert.equal(count(await page.calls(), 'lease.take'), 0)
  await page.act({ click: at(rect, 0.5, 0.5) })
  await page.waitFor(HELD)
  assert.equal(count(await page.calls(), 'lease.take'), 1, 'a press on the picture still takes')
})

check('a press that began in control does not take it back when let go', {}, async (page) => {
  await control(page)
  const middle = at(await picture(page), 0.5, 0.5)
  await page.act({ mousedown: middle })
  await page.act({ fixture: { name: 'lease.handBack', input: { spaceId: 'app', epoch: 2, note: '' } } })
  await page.waitFor(`document.querySelector('.pk-leave').hidden`, { what: 'control to leave mid-press' })
  await page.clearCalls()
  await page.act({ mouseup: middle })
  await sleep(400)
  assert.equal(count(await page.calls(), 'lease.take'), 0)
})

check('a click that ends beside the picture does not take control', { page: 'tab', width: 1280, height: 500 }, async (page) => {
  await page.waitFor(LIVE)
  const rect = await picture(page)
  await page.act({ drag: [...at(rect, 0.2, 0.2), rect.box.left + 5, rect.top + 50] })
  await sleep(300)
  assert.equal(count(await page.calls(), 'lease.take'), 0)
})

// What a screen reader sends: a click with no pointer press, and so no place on the canvas.
check('a click with no press before it takes control of a live picture, once', {}, async (page) => {
  const click = () => page.evaluate(`document.querySelector('.pk-canvas').click()`)
  await page.waitFor(LIVE)
  await click()
  await page.waitFor(HELD)
  await click()
  await sleep(400)
  assert.equal(count(await page.calls(), 'lease.take'), 1)
})

check('a click with no press does nothing where there is no live picture', { scenario: 'status-stopped' }, async (page) => {
  await reads(page, '.pk-overlay-text', 'This computer is off. Its files are kept.')
  await page.evaluate(`document.querySelector('.pk-canvas').click()`)
  await sleep(400)
  assert.equal(count(await page.calls(), 'lease.take'), 0)
})

const keys = async (page) => sent(await page.calls()).filter((event) => event.kind === 'key').map(short)

// The answer must not take the keyboard from where the person has gone on to type.
for (const [how, target] of [['the button', '.pk-take'], ['a click on the picture', '.pk-canvas']]) {
  check(`Take Control by ${how}, answered while a name is being typed, leaves the typing there`, {}, async (page) => {
    await page.waitFor(LIVE)
    await page.act({ hold: 'lease.take' })
    await page.act({ click: target })
    await click(page, '.pk-new', 'New computer')
    await page.waitFor(`document.activeElement.id === 'pk-new-name'`)
    await page.act({ type: 'my' })
    await page.act({ release: 'lease.take' })
    await reads(page, '.pk-strip-text', YOURS)
    await page.act({ type: 'box' })
    await sleep(600)
    assert.equal(await page.evaluate(`document.getElementById('pk-new-name').value`), 'mybox')
    assert.deepEqual(await keys(page), [])
  })
}

check('Take Control answered with the person still there gives the picture the keys', {}, async (page) => {
  await page.waitFor(LIVE)
  await page.act({ hold: 'lease.take' })
  await page.act({ click: '.pk-take' })
  await page.act({ release: 'lease.take' })
  await page.waitFor(HELD)
  await page.act({ type: 'a' })
  await sleep(600)
  assert.deepEqual(await keys(page), ['KeyA+', 'KeyA-'])
})

// Another view hands back while the note is being written here. What is typed next is still meant
// for the note, and a space must not press Take Control.
check('a note closed by another view leaves a space and letters pressing nothing', {}, async (page) => {
  await control(page)
  await page.act({ click: '.pk-hand-back' })
  await page.act({ type: 'hi' })
  await page.act({ fixture: { name: 'lease.handBack', input: { spaceId: 'app', epoch: 2, note: '' } } })
  await page.waitFor(`document.querySelector('.pk-note').hidden`, { what: 'the note to close' })
  await page.clearCalls()
  await page.act({ type: ' ab' })
  await page.act({ key: 'Enter' })
  await sleep(600)
  assert.equal(count(await page.calls(), 'lease.take'), 0)
  assert.deepEqual(await keys(page), [])
  assert.equal(await page.evaluate(`document.activeElement.className`), 'pk-strip-text')
})
