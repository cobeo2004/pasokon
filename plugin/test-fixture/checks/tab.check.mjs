// The full tab's layout at 1280 and 700 px: the toolbar, a picture that never moves, and no scrolling.
// What its menus do is in tab-menus.check.mjs.

import assert from 'node:assert/strict'
import { setTimeout as sleep } from 'node:timers/promises'
import { at, check, control, count, focused, HELD, LIVE, picture, reads, sent, shown, until } from './harness.mjs'
import { button, choose, CHORDS, COPY, EXTERNAL, groupsAt, labels, noScroll, open, openList, press, questionShown, SEND, WIDTHS } from './tab-page.mjs'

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

for (const width of WIDTHS) {
  const tab = { page: 'tab', width }
  const groups = groupsAt(width)

  check(`the toolbar holds what its width has room for (${width})`, tab, async (page) => {
    await control(page)
    await reads(page, '.pk-tab-name', 'app')
    await reads(page, '.pk-tab-status', 'Running')
    assert.equal(await page.evaluate(`document.querySelector('.pk-tab-bar').getBoundingClientRect().height`), 40)
    assert.deepEqual(
      await page.evaluate(`[...document.querySelectorAll('.pk-tab-bar .pk-menu > button')].filter((n) => n.getClientRects().length).map((n) => n.textContent)`),
      groups
    )
    const keys = CHORDS['agent-working'].map(([label]) => label)
    const own = [EXTERNAL, 'Restart', 'Suspend', 'Stop…', 'Reset…']
    const holds = width < 720 ? { More: [SEND, COPY, ...keys, ...own] } : { Clipboard: [SEND, COPY], 'Send keys': keys, More: own }
    for (const [group, expected] of Object.entries(holds)) {
      await open(page, width, group)
      assert.deepEqual(await labels(page), expected, group)
      const bottom = await page.evaluate(`document.querySelector('.pk-menu-list:not([hidden])').getBoundingClientRect().bottom`)
      assert.ok(bottom <= 800, `${group} ends at ${bottom}`)
      await noScroll(page)
      await page.act({ key: 'Escape' })
    }
  })

  check(`no menu, result or question moves or resizes the picture (${width})`, tab, async (page) => {
    await control(page)
    const before = await canvasBox(page)
    const same = async (when) => assert.deepEqual(await canvasBox(page), before, when)
    for (const group of groups) {
      await open(page, width, group)
      assert.equal(await openList(page), true)
      await same(`${group} open`)
      await page.act({ key: 'Escape' })
    }
    const bytes = (n) => ({ ok: true, value: { bytes: n } })
    const refused = (code, message) => ({ ok: false, error: { code, message } })
    const results = [
      [SEND, 'clipboard.send', bytes(12), 'Sent'],
      [COPY, 'clipboard.fetch', bytes(12), 'Copied'],
      [SEND, 'clipboard.send', bytes(0), 'Your clipboard has no text'],
      [COPY, 'clipboard.fetch', bytes(0), "That computer's clipboard has no text"],
      [SEND, 'clipboard.send', refused('too_large', 'Too much.'), "That's over 1 MB"],
      [COPY, 'clipboard.fetch', refused('backend_failed', 'The computer did not answer.'), 'The computer did not answer.']
    ]
    for (const [label, name, value, words] of results) {
      await answerWith(page, name, value)
      await choose(page, width, 'Clipboard', label)
      await reads(page, '.pk-tab-message', words)
      assert.equal(await shown(page, '.pk-tab-message'), true)
      await same(words)
    }
    await answerWith(page, 'space.run', refused('space_limit_reached', '3 computers are already running.'))
    await choose(page, width, 'More', 'Restart')
    await reads(page, '.pk-failure', '3 computers are already running.')
    await same('a refusal from More')
    for (const label of ['Stop…', 'Reset…']) {
      await choose(page, width, 'More', label)
      assert.equal(await questionShown(page), true)
      await same(`asked about ${label}`)
      await noScroll(page)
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
    for (const e of buttons) assert.ok(Math.abs(e.x - 0.5) < 0.005 && Math.abs(e.y - 0.75) < 0.005, `sent ${e.x}, ${e.y}`)
    assert.equal(count(calls, 'lease.take'), 1)
  })
}

check('a menu that moves into More as the frame narrows closes, and More takes the focus', { page: 'tab' }, async (page) => {
  await control(page)
  await press(page, button('Send keys'))
  await page.act({ resize: [700, 800] })
  await page.waitFor(`innerWidth === 700`)
  await sleep(200)
  assert.equal(await openList(page), false)
  assert.equal(await focused(page), 'More')
})

check('what the computer cannot do is not offered', { page: 'tab', scenario: 'no-extras' }, async (page) => {
  await page.waitFor(LIVE)
  assert.equal(await page.evaluate(`Boolean(${button('Clipboard')})`), false)
  await press(page, button('More'))
  assert.deepEqual(await labels(page), ['Restart', 'Stop…'])
})

check('a long name is cut, and the buttons stay', { page: 'tab', width: 420, scenario: 'long-name' }, async (page) => {
  await page.waitFor(LIVE)
  const name = `document.querySelector('.pk-tab-name')`
  assert.ok(await page.evaluate(`${name}.scrollWidth > ${name}.clientWidth`), 'the name is cut')
  assert.ok(await page.evaluate(`${button('More')}.getBoundingClientRect().right <= innerWidth`))
  await noScroll(page)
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
