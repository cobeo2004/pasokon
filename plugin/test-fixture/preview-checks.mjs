// Drives the fixture pages in headless Chrome and checks what only a DOM can show. The decisions
// behind these have their own tests beside the code.
// Run: node plugin/test-fixture/preview-checks.mjs [part of a check's name]

import assert from 'node:assert/strict'
import { setTimeout as sleep } from 'node:timers/promises'
import { launch } from './preview/launch.mjs'

const checks = []
const check = (name, options, run) => checks.push({ name, options, run })

const YOURS = "You're in control"
const HINT = "Agents can't click or type until you hand back. Press Control+Option to leave the desktop."
const LOST = 'Lost contact with pasokon. Trying again…'
/** A picture on show with nothing over it. */
const LIVE = `document.querySelector('.pk-screen:not([hidden])') !== null && document.querySelector('.pk-overlay').hidden`
const HELD = `document.activeElement.classList.contains('pk-canvas') && !document.querySelector('.pk-leave').hidden`

const textOf = (page, selector) => page.evaluate(`document.querySelector('${selector}')?.textContent ?? null`)
const shown = (page, selector) => page.evaluate(`Boolean(document.querySelector('${selector}')?.getClientRects().length)`)
const reads = (page, selector, text) =>
  page.waitFor(`document.querySelector('${selector}')?.textContent === ${JSON.stringify(text)}`, {
    ms: 8000,
    what: `${selector} to read ${text}`
  })
const focused = (page) =>
  page.evaluate(`(() => { const n = document.activeElement; return n === document.body ? '' : n.textContent || n.tagName })()`)
const focusIsCanvas = (page) => page.evaluate(`document.activeElement.classList.contains('pk-canvas')`)

const count = (calls, name) => calls.filter((call) => call.name === name).length
const takeOvers = (calls) => calls.filter((call) => call.name === 'viewer.open').map((call) => call.input.takeOver)
/** Every input event sent, with the epoch it went under. */
const sent = (calls) =>
  calls.filter((call) => call.name === 'viewer.input').flatMap((call) => call.input.events.map((e) => ({ ...e, epoch: call.input.epoch })))
const short = (e) => (e.kind === 'key' ? `${e.code}${e.down ? '+' : '-'}` : e.kind === 'button' ? `${e.button}${e.down ? '+' : '-'}` : e.kind)

async function until(what, probe, ms = 5000) {
  for (const end = Date.now() + ms; ; await sleep(40)) {
    const found = await probe()
    if (found) return found
    if (Date.now() > end) throw new Error(`Gave up waiting for ${what}.`)
  }
}

/** Where `object-fit: contain` draws the picture, worked out here and not by the code under test. */
const picture = (page) =>
  page.evaluate(`(() => {
    const canvas = document.querySelector('.pk-canvas')
    const box = canvas.getBoundingClientRect()
    const scale = Math.min(box.width / canvas.width, box.height / canvas.height)
    const width = canvas.width * scale
    const height = canvas.height * scale
    return { left: box.x + (box.width - width) / 2, top: box.y + (box.height - height) / 2, width, height, box: { left: box.x, width: box.width } }
  })()`)
const at = (rect, x, y) => [rect.left + rect.width * x, rect.top + rect.height * y]
const unpressable = (page, selector) =>
  page.evaluate(`document.querySelector('${selector}').getAttribute('aria-disabled') === 'true'`)
/** Where the canvas starts, and the top and height of whichever lease button is on show. */
const place = (page) =>
  page.evaluate(`(() => {
    const button = document.querySelector('.pk-take:not([hidden]), .pk-hand-back:not([hidden])').getBoundingClientRect()
    return { canvasTop: document.querySelector('.pk-canvas').getBoundingClientRect().top, buttonTop: button.top, buttonHeight: button.height }
  })()`)
/** WCAG contrast of an element's text against the background it is drawn on. */
const contrast = (page, selector) =>
  page.evaluate(`(() => {
    const light = (css) => {
      const [r, g, b] = css.match(/[\\d.]+/g).slice(0, 3).map((v) => (v / 255 <= 0.04045 ? v / 255 / 12.92 : ((v / 255 + 0.055) / 1.055) ** 2.4))
      return 0.2126 * r + 0.7152 * g + 0.0722 * b
    }
    const node = document.querySelector('${selector}')
    let back = node
    while (getComputedStyle(back).backgroundColor === 'rgba(0, 0, 0, 0)') back = back.parentElement
    const [high, low] = [light(getComputedStyle(node).color), light(getComputedStyle(back).backgroundColor)].sort((a, b) => b - a)
    return (high + 0.05) / (low + 0.05)
  })()`)
/** A theme variable as `getComputedStyle` writes a colour. */
const colour = (page, variable) =>
  page.evaluate(`(() => {
    const node = document.body.appendChild(document.createElement('i'))
    node.style.background = 'var(${variable})'
    const found = getComputedStyle(node).backgroundColor
    node.remove()
    return found
  })()`)

async function control(page) {
  await page.waitFor(LIVE, { what: 'a picture' })
  await page.act({ click: '.pk-take' })
  await page.waitFor(HELD, { what: 'control' })
  await page.clearCalls()
}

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

check('a drag and typing arrive in order, at the right places', { page: 'tab' }, async (page) => {
  await control(page)
  const rect = await picture(page)
  assert.ok(rect.left > rect.box.left + 20, 'the tab has a letterbox to test against')
  await page.act({ click: [rect.box.left + 5, rect.top + 40] }) // in the letterbox: ignored
  await page.act({ drag: [...at(rect, 0.25, 0.25), ...at(rect, 0.75, 0.5)] })
  await page.act({ type: 'ls' })
  const events = await until('the last key', async () => {
    const all = sent(await page.calls())
    return all.some((e) => short(e) === 'KeyS-') && all
  })
  const rest = events.filter((e) => e.kind !== 'move')
  assert.deepEqual(rest.map(short), ['left+', 'left-', 'KeyL+', 'KeyL-', 'KeyS+', 'KeyS-'])
  const near = (e, x, y) => Math.abs(e.x - x) < 0.005 && Math.abs(e.y - y) < 0.005
  assert.ok(near(rest[0], 0.25, 0.25), `pressed at ${rest[0].x}, ${rest[0].y}`)
  assert.ok(near(rest[1], 0.75, 0.5), `let go at ${rest[1].x}, ${rest[1].y}`)
  const dragged = events.slice(events.indexOf(rest[0]) + 1, events.indexOf(rest[1]))
  assert.ok(dragged.length >= 3, `the drag keeps its shape: ${dragged.length} points`)
  assert.ok(dragged.every((e, i) => e.kind === 'move' && (i === 0 || e.x >= dragged[i - 1].x)))
  // The scenario's lease is epoch 1, so taking it makes 2.
  assert.deepEqual([...new Set(events.map((e) => e.epoch))], [2])
})

check('the wheel in control scrolls in CSS pixels, down positive', {}, async (page) => {
  await control(page)
  await page.act({ wheel: [...at(await picture(page), 0.5, 0.5), 0, 120] })
  const scroll = await until('a scroll', async () => sent(await page.calls()).find((e) => e.kind === 'scroll'))
  assert.deepEqual([scroll.dx, scroll.dy], [0, 120])
})

check('a right click in control goes to the Space, and opens no menu here', {}, async (page) => {
  await control(page)
  await page.evaluate(`addEventListener('contextmenu', (e) => (window.prevented = e.defaultPrevented))`)
  await page.act({ rightclick: '.pk-canvas' })
  await until('the release', async () => sent(await page.calls()).some((e) => short(e) === 'right-'))
  assert.equal(await page.evaluate('window.prevented'), true)
  assert.ok(sent(await page.calls()).some((e) => short(e) === 'right+'))
})

check('Control+Option leaves the canvas and keeps the lease', {}, async (page) => {
  await control(page)
  await page.act({ key: 'Control+Alt' })
  assert.equal(await focusIsCanvas(page), false)
  await until('the releases', async () => sent(await page.calls()).filter((e) => !e.down).length >= 2)
  await page.act({ type: 'x' })
  await sleep(500)
  const calls = await page.calls()
  assert.ok(!sent(calls).some((e) => e.code === 'KeyX'))
  assert.equal(count(calls, 'lease.handBack'), 0)
  assert.equal(await textOf(page, '.pk-strip-text'), YOURS)
})

check('hand back waits for the releases, then sends lease.handBack with the note', {}, async (page) => {
  await control(page)
  await page.act({ hold: 'viewer.input' })
  await page.act({ down: 'Shift' })
  await page.act({ click: '.pk-hand-back' })
  await page.act({ type: 'done' })
  const before = await picture(page)
  await page.act({ click: '.pk-send' })
  assert.equal(await textOf(page, '.pk-send'), 'Handing back…')
  assert.equal(await textOf(page, '.pk-hand-back'), 'Hand Back', 'one button says it, not two')
  assert.equal((await picture(page)).top, before.top, 'the picture does not move while handing back')
  await sleep(300)
  assert.equal(count(await page.calls(), 'lease.handBack'), 0, 'not while the releases are on their way')
  await page.act({ release: 'viewer.input' })
  await reads(page, '.pk-strip-text', 'No agent active')
  const calls = (await page.calls()).filter((call) => call.name === 'viewer.input' || call.name === 'lease.handBack')
  assert.deepEqual(
    calls.map((call) => (call.name === 'lease.handBack' ? call.name : call.input.events.map(short).join(' '))),
    ['ShiftLeft+', 'ShiftLeft-', 'lease.handBack']
  )
  assert.deepEqual(calls.at(-1).input, { spaceId: 'app', epoch: 2, note: 'done' })
  assert.equal(await shown(page, '.pk-note'), false)
})

check('a new Snapshot keeps the note, the caret, the focus and an open menu', { scenario: 'hand-back-note' }, async (page) => {
  await page.waitFor(LIVE)
  await page.act({ click: '.pk-hand-back' })
  await page.act({ type: 'hello world' })
  for (let i = 0; i < 5; i++) await page.act({ key: 'ArrowLeft' })
  await page.act({ fixture: { name: 'fixture.set', input: { name: 'lease-human' } } })
  await reads(page, '.pk-strip-text', YOURS)
  assert.deepEqual(
    await page.evaluate(`(() => { const n = document.querySelector('.pk-note textarea'); return [n.value, n.selectionStart, document.activeElement === n] })()`),
    ['hello world', 6, true]
  )

  await page.act({ click: '.pk-menu > button' })
  await page.act({ key: 'ArrowDown' })
  const before = await focused(page)
  await page.act({ fixture: { name: 'fixture.set', input: { name: 'hand-back-note' } } })
  await page.waitFor(`document.querySelector('.pk-strip-text').textContent.includes('asked')`)
  assert.equal(await shown(page, '.pk-menu-list'), true)
  assert.equal(await focused(page), before)
})

check('Command+Enter sends the note, which is then cleared', { scenario: 'hand-back-note' }, async (page) => {
  await page.waitFor(LIVE)
  await page.act({ click: '.pk-hand-back' })
  await page.act({ type: 'signed in' })
  await page.act({ key: 'Meta+Enter' })
  await reads(page, '.pk-strip-text', 'No agent active')
  const back = (await page.calls()).find((call) => call.name === 'lease.handBack')
  assert.equal(back.input.note, 'signed in')
  assert.equal(await page.evaluate(`document.querySelector('.pk-note textarea').value`), '')
})

check('the menu and its confirmation work from the keyboard', {}, async (page) => {
  await page.waitFor(LIVE)
  await page.evaluate(`document.querySelector('.pk-menu > button').focus()`)
  const item = async () => (await focused(page)).replace(/(Viewer|computer|…)(.*)$/, '$1')
  const keys = async (...names) => {
    for (const key of names) await page.act({ key })
  }
  await keys('ArrowDown')
  assert.equal(await item(), 'Open External Viewer')
  await keys('ArrowDown')
  assert.match(await focused(page), /^Send my clipboard.*Take control first$/)
  await keys('Enter') // disabled: nothing happens, and the reason stays readable
  assert.equal(await shown(page, '.pk-menu-list'), true)
  assert.equal(count(await page.calls(), 'clipboard.send'), 0)
  await keys('End')
  assert.equal(await item(), 'Stop…')
  await keys('Home')
  assert.equal(await item(), 'Open External Viewer')
  await keys('ArrowUp')
  assert.equal(await item(), 'Stop…')
  await keys('Escape')
  assert.equal(await shown(page, '.pk-menu-list'), false)
  assert.equal(await focused(page), 'More')

  await keys('ArrowUp', 'Enter')
  assert.equal(await shown(page, 'body > .pk-confirm'), true)
  assert.equal(await focused(page), 'Cancel')
  await keys('Escape')
  assert.equal(await shown(page, 'body > .pk-confirm'), false)
  assert.equal(await focused(page), 'More')
  assert.equal(count(await page.calls(), 'space.run'), 0)

  await keys('ArrowUp', 'Enter', 'Tab')
  assert.equal(await focused(page), 'Stop')
  await keys('Enter')
  await until('the stop', async () => count(await page.calls(), 'space.run') === 1)

  await page.act({ click: '.pk-menu > button' })
  assert.equal(await shown(page, '.pk-menu-list'), true)
  await page.act({ click: '.fx-name' })
  assert.equal(await shown(page, '.pk-menu-list'), false)
})

check('Stop over a suspended picture asks first', { scenario: 'suspended' }, async (page) => {
  const stop = '.pk-overlay .pk-actions .pk-button:nth-child(2)'
  await reads(page, stop, 'Stop')
  await page.act({ click: stop })
  assert.equal(await focused(page), 'Cancel')
  assert.match(await textOf(page, '.pk-overlay .pk-confirm p'), /^Stop app\? .*unsaved work is lost\.$/)
  await page.act({ key: 'Escape' })
  assert.equal(await focused(page), 'Stop')
  assert.equal(count(await page.calls(), 'space.run'), 0)
  await page.act({ key: 'Enter' })
  await page.act({ key: 'Tab' })
  await page.act({ key: 'Enter' })
  await reads(page, '.pk-overlay-text', 'This computer is off. Its files are kept.')
  assert.deepEqual((await page.calls()).find((call) => call.name === 'space.run').input, { spaceId: 'app', op: 'stop' })
})

for (const [kind, text] of [['panel', 'Live in the full tab'], ['tab', 'Live in another view']]) {
  check(`a displaced ${kind} waits for the person, and Show here brings the picture back`, { page: kind }, async (page) => {
    await page.waitFor(LIVE)
    await page.act({ fixture: { name: 'fixture.act', input: { do: 'end', why: 'displaced' } } })
    await reads(page, '.pk-overlay-text', text)
    await sleep(2500) // past a heartbeat
    assert.deepEqual(takeOvers(await page.calls()), [true])
    assert.equal(await textOf(page, '.pk-overlay .pk-button'), 'Show here')
    await page.act({ click: '.pk-overlay .pk-button' })
    await page.waitFor(LIVE)
    assert.deepEqual(takeOvers(await page.calls()), [true, true])
  })
}

check('a stalled picture says so, then offers Try again', {}, async (page) => {
  await page.waitFor(LIVE)
  const fail = { fixture: { name: 'fixture.act', input: { do: 'end', why: 'stream_failed' } } }
  await page.act({ fixture: { name: 'fixture.act', input: { do: 'stall' } } })
  await page.act(fail)
  await reads(page, '.pk-overlay-text', 'The picture has stopped. Reconnecting…')
  await sleep(300) // until the new viewer is open, so there is one to end
  await page.act(fail)
  await reads(page, '.pk-overlay-text', "Can't show the desktop right now.")
  await page.act({ fixture: { name: 'fixture.act', input: { do: 'resume' } } })
  await page.act({ click: '.pk-overlay .pk-button' })
  await page.waitFor(LIVE)
  assert.deepEqual(takeOvers(await page.calls()), [true, false, true])
})

const OFFLINE = { fixture: { name: 'fixture.act', input: { do: 'offline' } } }
const ONLINE = { fixture: { name: 'fixture.act', input: { do: 'online' } } }

check('lost contact dims the picture and stops input', {}, async (page) => {
  await control(page)
  await page.act(OFFLINE)
  await reads(page, '.pk-overlay-text', LOST)
  await page.clearCalls()
  await page.act({ type: 'a' })
  await sleep(500)
  assert.equal(count(await page.calls(), 'viewer.input'), 0)
  await page.act(ONLINE)
  await page.waitFor(LIVE, { ms: 10_000 })
  assert.equal(await textOf(page, '.pk-strip-text'), YOURS)
})

check('while contact is lost Take Control cannot be pressed', {}, async (page) => {
  await page.waitFor(LIVE)
  await page.act(OFFLINE)
  await reads(page, '.pk-overlay-text', LOST)
  assert.equal(await unpressable(page, '.pk-take'), true)
  await page.clearCalls()
  await page.act({ click: '.pk-take' })
  assert.equal(count(await page.calls(), 'lease.take'), 0)
  await page.act(ONLINE)
  await page.waitFor(`document.querySelector('.pk-take').getAttribute('aria-disabled') === 'false'`, { ms: 10_000 })
})

check('while contact is lost Hand Back cannot be pressed, and the note stays', {}, async (page) => {
  await control(page)
  await page.act({ click: '.pk-hand-back' })
  await page.act({ type: 'kept' })
  await page.act(OFFLINE)
  await reads(page, '.pk-overlay-text', LOST)
  assert.equal(await unpressable(page, '.pk-hand-back'), true)
  assert.equal(await unpressable(page, '.pk-send'), true)
  await page.clearCalls()
  await page.act({ key: 'Meta+Enter' })
  await page.act({ click: '.pk-send' })
  assert.equal(count(await page.calls(), 'lease.handBack'), 0)
  assert.equal(await page.evaluate(`document.querySelector('.pk-note textarea').value`), 'kept')
  await page.act(ONLINE)
  await page.waitFor(`document.querySelector('.pk-send').getAttribute('aria-disabled') === 'false'`, { ms: 10_000 })
  assert.equal(await page.evaluate(`document.querySelector('.pk-note textarea').value`), 'kept')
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

for (const theme of ['light', 'dark']) {
  check(`a request for help has a filled Take Control, readable in ${theme}`, { scenario: 'lease-asks', theme }, async (page) => {
    await reads(page, '.pk-strip-text', 'Claude needs you')
    const background = (selector) => page.evaluate(`getComputedStyle(document.querySelector('${selector}')).backgroundColor`)
    assert.equal(await background('.pk-take'), await colour(page, '--orca-primary'), 'filled')
    assert.equal(await background('.pk-hand-back'), await colour(page, '--orca-secondary'))
    for (const selector of ['.pk-take', '.pk-hand-back', '.pk-strip-text', '.pk-strip-reason', '.pk-strip-waits']) {
      const found = await contrast(page, selector)
      assert.ok(found >= 4.5, `${selector} is ${found.toFixed(1)}:1`)
    }
  })
}

check("Command+V says whose clipboard was pasted, once in a page's life", {}, async (page) => {
  await control(page)
  assert.equal(await shown(page, '.pk-notice'), false)
  await page.act({ key: 'Meta+v' })
  await reads(page, '.pk-notice', "That pasted this computer's clipboard. To paste from your Mac, open the full tab and use Send my clipboard.")
  await page.act({ click: '.pk-hand-back' })
  await page.act({ key: 'Meta+Enter' })
  await page.waitFor(`document.querySelector('.pk-notice').hidden`)
  await control(page)
  await page.act({ key: 'Meta+v' })
  assert.equal(await shown(page, '.pk-notice'), false)
})

check('the hand-back box mentions an external viewer that was opened', {}, async (page) => {
  await control(page)
  await page.act({ click: '.pk-hand-back' })
  assert.equal(await shown(page, '.pk-note-external'), false)
  await page.act({ click: '.pk-menu > button' })
  await page.waitFor(`document.querySelector('.pk-menu-item').getAttribute('aria-disabled') === 'false'`)
  await page.act({ click: '.pk-menu-item' })
  assert.deepEqual(page.orcaCalls.map((call) => call.note), ['openExternal'])
  assert.equal(await textOf(page, '.pk-note-external'), 'This also closes the external viewer.')
  assert.equal(await shown(page, '.pk-note-external'), true)
})

check('markup in a name, an agent or a reason shows as text', { scenario: 'markup-in-text' }, async (page) => {
  await page.waitFor(LIVE)
  const reason = '<img src=x onerror="window.injected=true">'
  assert.equal(await textOf(page, '.pk-strip-reason'), reason)
  assert.equal(await textOf(page, '.pk-strip-text'), '<b>Claude</b> needs you')
  assert.equal(await textOf(page, '.fx-name'), '<i>app</i>')
  assert.equal(await textOf(page, '[aria-live="assertive"]'), `<b>Claude</b> needs you. ${reason}`)
  assert.equal(await page.evaluate(`document.querySelectorAll('img, i, b').length`), 0)
  assert.equal(await page.evaluate(`window.injected === undefined`), true)
})

const only = process.argv[2]
const chosen = checks.filter((c) => !only || c.name.includes(only))
const preview = await launch()
const failures = new Map()
try {
  let next = 0
  const lane = async () => {
    for (let i = next++; i < chosen.length; i = next++) {
      const { name, options, run } = chosen[i]
      let page
      try {
        page = await preview.open(options)
        await run(page)
        assert.deepEqual(page.errors, [], 'the page reported errors')
      } catch (error) {
        failures.set(i, error)
      } finally {
        await page?.close()
      }
    }
  }
  await Promise.all([lane(), lane(), lane()])
} finally {
  await preview.close()
}
chosen.forEach(({ name }, i) => {
  console.log(`${failures.has(i) ? '✖' : '✔'} ${name}`)
  if (failures.has(i)) console.log(String(failures.get(i).stack ?? failures.get(i)).replace(/^/gm, '    '))
})
console.log(`${chosen.length} checks, ${chosen.length - failures.size} passed, ${failures.size} failed`)
if (failures.size) process.exitCode = 1
