// The full tab's layout at each width: the toolbar, a picture that never moves, and nothing past the
// frame. What its menus do is in tab-menus.check.mjs.

import assert from 'node:assert/strict'
import { setTimeout as sleep } from 'node:timers/promises'
import { at, check, control, count, HELD, LIVE, picture, reads, sent, shown, until } from './harness.mjs'
import { button, choose, CHORDS, COPY, EXTERNAL, GROUPS, labels, listInFrame, nothingSticksOut, noScroll, open, openList, press, questionShown, SEND, WIDTHS } from './tab-page.mjs'

const BUTTONS = `[...document.querySelectorAll('.pk-tab-bar .pk-menu > button')].filter((n) => n.getClientRects().length)`
const canvasBox = (page) =>
  page.evaluate(`(() => { const b = document.querySelector('.pk-canvas').getBoundingClientRect(); return [b.x, b.y, b.width, b.height] })()`)

/** From now on the page's own bridge answers `name` with this, as a worker might. */
const answerWith = (page, name, value) =>
  page.evaluate(`(() => {
    const bridge = window.orca.plugin
    const real = (bridge.real ??= bridge.request)
    bridge.faked = { ...bridge.faked, [${JSON.stringify(name)}]: ${JSON.stringify(value)} }
    bridge.request = (n, input, options) => (n in bridge.faked ? Promise.resolve(bridge.faked[n]) : real(n, input, options))
  })()`)

/** Where the name row and the buttons are, and whether anything but the name had to give way. */
const toolbar = (page) =>
  page.evaluate(`(() => {
    const box = (s) => document.querySelector(s).getBoundingClientRect()
    const whole = (n) => n.scrollWidth <= n.clientWidth && n.getBoundingClientRect().height < 32
    const name = document.querySelector('.pk-tab-name')
    return {
      height: box('.pk-tab-bar').height,
      rows: box('.pk-tab-menus').top >= box('.pk-tab-title').bottom ? 2 : 1,
      buttons: ${BUTTONS}.map((n) => n.textContent),
      whole: [...${BUTTONS}, document.querySelector('.pk-tab-status')].every(whole),
      nameCut: name.scrollWidth > name.clientWidth,
      ellipsis: getComputedStyle(name).textOverflow
    }
  })()`)

const keys = CHORDS['agent-working'].map(([label]) => label)
const HOLDS = { Clipboard: [SEND, COPY], 'Send keys': keys, More: [EXTERNAL, 'Restart', 'Suspend', 'Stop…', 'Reset…'] }

for (const width of WIDTHS) {
  const tab = { page: 'tab', width }
  const narrow = width < 480

  check(`all three buttons are there, each with its own items inside the frame (${width})`, tab, async (page) => {
    await control(page)
    await reads(page, '.pk-tab-name', 'app')
    await reads(page, '.pk-tab-status', 'Running')
    const bar = await toolbar(page)
    assert.deepEqual([bar.buttons, bar.rows, bar.whole, bar.nameCut], [GROUPS, narrow ? 2 : 1, true, false])
    if (!narrow) assert.equal(bar.height, 40)
    await nothingSticksOut(page, 'at rest')
    for (const group of GROUPS) {
      await open(page, group)
      assert.deepEqual(await labels(page), HOLDS[group], group)
      await listInFrame(page, group)
      await noScroll(page)
      await page.act({ key: 'Escape' })
    }
  })

  check(`no menu, result or question moves or resizes the picture (${width})`, tab, async (page) => {
    await control(page)
    const before = await canvasBox(page)
    const same = async (when) => assert.deepEqual(await canvasBox(page), before, when)
    for (const group of GROUPS) {
      await open(page, group)
      assert.equal(await openList(page), true)
      await same(`${group} open`)
      await page.act({ key: 'Escape' })
    }
    const bytes = (n) => ({ ok: true, value: { bytes: n } })
    const refused = (code, message) => ({ ok: false, error: { code, message } })
    const results = [
      [SEND, 'clipboard.send', bytes(12), "Sent. It stays on that computer's clipboard after you hand back."],
      [COPY, 'clipboard.fetch', bytes(12), 'Copied'],
      [SEND, 'clipboard.send', bytes(0), 'Your clipboard has no text'],
      [COPY, 'clipboard.fetch', bytes(0), "That computer's clipboard has no text"],
      [SEND, 'clipboard.send', refused('too_large', 'Too much.'), "That's over 1 MB"],
      [COPY, 'clipboard.fetch', refused('backend_failed', 'The computer did not answer.'), 'The computer did not answer.']
    ]
    for (const [label, name, value, words] of results) {
      await answerWith(page, name, value)
      await choose(page, 'Clipboard', label)
      await reads(page, '.pk-tab-message', words)
      assert.equal(await shown(page, '.pk-tab-message'), true)
      await same(words)
      await nothingSticksOut(page, words)
    }
    await answerWith(page, 'space.run', refused('space_limit_reached', '3 computers are already running.'))
    await choose(page, 'More', 'Restart')
    await reads(page, '.pk-failure', '3 computers are already running.')
    await same('a refusal from More')
    for (const label of ['Stop…', 'Reset…']) {
      await choose(page, 'More', label)
      assert.equal(await questionShown(page), true)
      await same(`asked about ${label}`)
      await nothingSticksOut(page, `asked about ${label}`)
      await page.act({ key: 'Escape' })
    }
  })

  check(`a click on the picture takes control once, and only later clicks are sent (${width})`, tab, async (page) => {
    await page.waitFor(LIVE)
    await page.act({ click: at(await picture(page), 0.25, 0.25) })
    await page.waitFor(HELD)
    await sleep(600)
    let calls = await page.calls()
    assert.equal(count(calls, 'lease.take'), 1)
    assert.equal(count(calls, 'viewer.input'), 0, 'no click before control')
    await page.act({ click: at(await picture(page), 0.5, 0.75) })
    await until('the release', async () => sent(await page.calls()).some((e) => e.kind === 'button' && !e.down))
    calls = await page.calls()
    const buttons = sent(calls).filter((e) => e.kind === 'button')
    assert.deepEqual(buttons.map((e) => [e.button, e.down]), [['left', true], ['left', false]])
    // Within a pixel and a half of the picture, however small it is drawn.
    const { width: across, height: down } = await picture(page)
    for (const e of buttons) assert.ok(Math.abs(e.x - 0.5) * across < 1.5 && Math.abs(e.y - 0.75) * down < 1.5, `sent ${e.x}, ${e.y}`)
    assert.equal(count(calls, 'lease.take'), 1)
  })
}

// 479 and 480 are either side of where the toolbar takes its second row, and gives the name all of one.
for (const [width, rows, cut] of [[320, 2, true], [479, 2, false], [480, 1, true]]) {
  check(`a long name is cut before anything else gives way (${width})`, { page: 'tab', width, scenario: 'long-name' }, async (page) => {
    await page.waitFor(LIVE)
    const bar = await toolbar(page)
    assert.deepEqual([bar.buttons, bar.rows, bar.whole, bar.nameCut, bar.ellipsis], [GROUPS, rows, true, cut, 'ellipsis'])
    await nothingSticksOut(page, 'at rest')
  })
}

check('an open menu stays inside a narrow frame that is short too', { page: 'tab', width: 320, height: 300 }, async (page) => {
  await control(page)
  for (const group of GROUPS) {
    await open(page, group)
    await listInFrame(page, group)
    await page.act({ key: 'Escape' })
  }
})

check('nothing sticks out of a 320 px frame while the agent asks, or while a note is written', { page: 'tab', width: 320, scenario: 'agent-asks' }, async (page) => {
  await page.waitFor(LIVE)
  await nothingSticksOut(page, 'the agent asks')
  await control(page)
  await press(page, `document.querySelector('.pk-hand-back')`)
  await page.waitFor(`document.querySelector('.pk-note textarea')?.getClientRects().length > 0`)
  await nothingSticksOut(page, 'a note is open')
})

check('what the computer cannot do is not offered', { page: 'tab', scenario: 'no-extras' }, async (page) => {
  await page.waitFor(LIVE)
  assert.deepEqual((await toolbar(page)).buttons, ['Send keys', 'More'])
  await press(page, button('More'))
  assert.deepEqual(await labels(page), ['Restart', 'Stop…'])
})

for (const [file, words] of [
  ['not a computer', "This file doesn't point to a computer."],
  ['{"version":1,"spaceId":"gone"}', 'This computer no longer exists.']
]) {
  check(`a file that names no computer says so, and shows nothing else: ${words}`, { page: 'tab', file }, async (page) => {
    await reads(page, '.pk-tab-nothing', words)
    for (const selector of ['.pk-tab-bar', '.pk-strip', '.pk-canvas']) assert.equal(await shown(page, selector), false, selector)
  })
}
