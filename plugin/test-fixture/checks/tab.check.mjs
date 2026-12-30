// The full tab at both of its layouts: three buttons at 1280 px, and everything in More at 700.

import assert from 'node:assert/strict'
import { setTimeout as sleep } from 'node:timers/promises'
import { at, check, control, count, focused, focusIsCanvas, HELD, LIVE, picture, reads, sent, shown, textOf, until } from './harness.mjs'

const WIDTHS = [1280, 700]
const SEND = 'Send my clipboard to this computer'
const COPY = "Copy this computer's clipboard to my Mac"
const EXTERNAL = 'Open External Viewer'
const LOST = 'Lost contact with pasokon. Trying again…'
const CTRL = ['ControlLeft', 'Control', 'control']
const ALT = ['AltLeft', 'Alt', 'alt']
const COMMAND = ['MetaLeft', 'Meta', 'meta']

const line = (e) => `${e.code}${e.down ? '+' : '-'} ${e.key} [${e.mods}]`
/** The modifier down, the key down and up, the modifier up: what a chord is to arrive as. */
const chord = ([code, key, mod], other, name) => [
  `${code}+ ${key} [${mod}]`,
  `${other}+ ${name} [${mod}]`,
  `${other}- ${name} [${mod}]`,
  `${code}- ${key} []`
]
const letters = (held, prefix) => ['W', 'T', 'N', 'Q'].map((l) => [`${prefix}+${l}`, chord(held, `Key${l}`, l.toLowerCase())])
const CHORDS = {
  'agent-working': [
    ...letters(CTRL, 'Ctrl'),
    ['Alt+Tab', chord(ALT, 'Tab', 'Tab')],
    ['Super', ['MetaLeft+ Meta [meta]', 'MetaLeft- Meta []']],
    ['Print Screen', ['PrintScreen+ PrintScreen []', 'PrintScreen- PrintScreen []']]
  ],
  'mac-guest': [...letters(COMMAND, 'Command'), ['Command+Tab', chord(COMMAND, 'Tab', 'Tab')]]
}

const button = (label) =>
  `[...document.querySelectorAll('.pk-tab-bar .pk-menu > button')].find((n) => n.textContent === ${JSON.stringify(label)} && n.getClientRects().length)`
const ROWS = `[...document.querySelectorAll('.pk-menu-item')].filter((n) => n.getClientRects().length)`
const row = (label) => `${ROWS}.find((n) => n.firstChild.textContent === ${JSON.stringify(label)})`
/** Each item on show as [label, its second line, whether it is disabled]. */
const listed = (page) =>
  page.evaluate(`${ROWS}.map((n) => [n.firstChild.textContent, n.lastChild.hidden ? '' : n.lastChild.textContent, n.getAttribute('aria-disabled') === 'true'])`)
const labels = async (page) => (await listed(page)).map(([label]) => label)

async function press(page, expression) {
  const middle = await page.evaluate(`(() => {
    const node = ${expression}
    if (!node) return null
    node.scrollIntoView({ block: 'nearest' })
    const box = node.getBoundingClientRect()
    return [box.x + box.width / 2, box.y + box.height / 2]
  })()`)
  assert.ok(middle, `there is nothing to press: ${expression}`)
  await page.act({ click: middle })
}

/** Opens the menu that has this group's items: its own when wide, More when narrow. */
const open = (page, width, group) => press(page, button(width < 720 ? 'More' : group))
async function choose(page, width, group, label) {
  await open(page, width, group)
  await press(page, row(label))
}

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

const noScroll = async (page) =>
  assert.deepEqual(
    await page.evaluate(`[document.documentElement.scrollWidth - innerWidth, document.documentElement.scrollHeight - innerHeight]`),
    [0, 0],
    'the page does not scroll'
  )

const questionShown = (page) => shown(page, '.pk-tab-question .pk-confirm')
const openList = (page) => shown(page, '.pk-tab-bar .pk-menu-list:not([hidden])')

for (const width of WIDTHS) {
  const tab = { page: 'tab', width }
  const groups = width < 720 ? ['More'] : ['Clipboard', 'Send keys', 'More']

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

  for (const [scenario, chords] of Object.entries(CHORDS)) {
    check(`each Send keys item of ${scenario} sends exactly its chord (${width})`, { ...tab, scenario }, async (page) => {
      await control(page)
      await open(page, width, 'Send keys')
      const offered = (await labels(page)).filter((label) => /\+|^Super$|^Print Screen$/.test(label))
      assert.deepEqual(offered, chords.map(([label]) => label))
      await page.act({ key: 'Escape' })
      for (const [label, expected] of chords) {
        await page.clearCalls()
        await choose(page, width, 'Send keys', label)
        await until(label, async () => sent(await page.calls()).length >= expected.length)
        await sleep(200) // and nothing more comes
        const events = sent(await page.calls())
        assert.deepEqual(events.map(line), expected, label)
        const held = new Set()
        for (const e of events) e.down ? held.add(e.code) : held.delete(e.code)
        assert.deepEqual([...held], [], `${label} leaves nothing held`)
        assert.equal(await focusIsCanvas(page), true, 'typing goes on in the picture')
      }
    })
  }

  check(`the Clipboard items are off without control, and send one request with it (${width})`, tab, async (page) => {
    await page.waitFor(LIVE)
    await open(page, width, 'Clipboard')
    const clipboard = async () => (await listed(page)).filter(([label]) => label === SEND || label === COPY)
    assert.deepEqual(await clipboard(), [[SEND, 'Take control first', true], [COPY, 'Take control first', true]])
    await press(page, row(SEND))
    await page.act({ key: 'Escape' })
    assert.equal(count(await page.calls(), 'clipboard.send'), 0)

    await control(page)
    await page.act({ hold: 'clipboard.send' })
    await choose(page, width, 'Clipboard', SEND)
    assert.equal(await focusIsCanvas(page), true, 'typing goes on in the picture')
    await open(page, width, 'Clipboard')
    assert.deepEqual(await clipboard(), [[SEND, 'Working…', true], [COPY, 'Working…', true]])
    await page.act({ key: 'Escape' })
    await page.act({ release: 'clipboard.send' })
    await reads(page, '.pk-tab-message', 'Sent')
    await choose(page, width, 'Clipboard', COPY)
    await reads(page, '.pk-tab-message', 'Copied')
    assert.equal(await focusIsCanvas(page), true)
    const asked = (await page.calls()).filter((call) => call.name.startsWith('clipboard.'))
    assert.deepEqual(asked.map((call) => [call.name, call.input]), [
      ['clipboard.send', { spaceId: 'app' }],
      ['clipboard.fetch', { spaceId: 'app' }]
    ])
  })

  check(`the external viewer waits for its address, and a press opens it once (${width})`, tab, async (page) => {
    await control(page)
    await page.act({ hold: 'external.prepare' })
    await open(page, width, 'More')
    const external = async () => (await listed(page)).find(([label]) => label === EXTERNAL)
    assert.deepEqual(await external(), [EXTERNAL, 'Preparing…', true])
    await press(page, row(EXTERNAL))
    assert.deepEqual(page.orcaCalls, [])
    await page.act({ release: 'external.prepare' })
    await page.waitFor(`${row(EXTERNAL)}.getAttribute('aria-disabled') === 'false'`)
    assert.deepEqual(await external(), [EXTERNAL, 'Closes when you hand back. Open it again to watch.', false])
    await press(page, row(EXTERNAL))
    assert.deepEqual(page.orcaCalls.map((call) => call.note), ['openExternal'])
    await press(page, `document.querySelector('.pk-hand-back')`)
    assert.equal(await shown(page, '.pk-note-external'), true)
  })

  check(`Reset asks first, over the picture (${width})`, tab, async (page) => {
    await page.waitFor(LIVE)
    const runs = async () => (await page.calls()).filter((call) => call.name === 'space.run').map((call) => call.input)
    await choose(page, width, 'More', 'Reset…')
    await reads(page, '.pk-tab-question .pk-confirm p', 'Reset app? Everything on it is erased and it starts fresh.')
    assert.equal(await focused(page), 'Cancel')
    await page.act({ key: 'Escape' })
    assert.equal(await questionShown(page), false)
    assert.equal(await focused(page), 'More')
    assert.deepEqual(await runs(), [])
    await choose(page, width, 'More', 'Reset…')
    await page.act({ key: 'Tab' })
    await page.act({ key: 'Enter' })
    await until('the reset', async () => (await runs()).length)
    assert.deepEqual(await runs(), [{ spaceId: 'app', op: 'reset' }])
  })

  check(`a question about a computer that has gone is withdrawn (${width})`, tab, async (page) => {
    await page.waitFor(LIVE)
    await choose(page, width, 'More', 'Reset…')
    await page.act({ fixture: { name: 'fixture.set', input: { name: 'unknown-space' } } })
    await reads(page, '.pk-tab-nothing', 'This computer no longer exists.')
    assert.equal(await questionShown(page), false)
    assert.equal(count(await page.calls(), 'space.run'), 0)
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

  check(`a Snapshot leaves an open menu open, with its focus (${width})`, tab, async (page) => {
    await page.waitFor(LIVE)
    await open(page, width, 'Send keys')
    await page.act({ key: 'ArrowDown' })
    const before = await focused(page)
    await page.act({ fixture: { name: 'fixture.set', input: { name: 'lease-asks' } } })
    await reads(page, '.pk-strip-text', 'Claude needs you')
    assert.equal(await openList(page), true)
    assert.equal(await focused(page), before)
  })

  check(`while contact is lost every item says so (${width})`, tab, async (page) => {
    await control(page)
    await page.act({ fixture: { name: 'fixture.act', input: { do: 'offline' } } })
    await reads(page, '.pk-overlay-text', LOST)
    for (const group of groups) {
      await open(page, width, group)
      assert.deepEqual([...new Set((await listed(page)).map(([, note, off]) => `${note} ${off}`))], ['Lost contact true'], group)
      await page.act({ key: 'Escape' })
    }
  })
}

check('opening a menu lets go of what is held', { page: 'tab' }, async (page) => {
  await control(page)
  await page.act({ down: 'Shift' })
  const has = (short) => async () => sent(await page.calls()).some((e) => `${e.code}${e.down ? '+' : '-'}` === short)
  await until('the press', has('ShiftLeft+'))
  await press(page, button('Send keys'))
  await until('the release', has('ShiftLeft-'))
})

check('a result goes after four seconds', { page: 'tab' }, async (page) => {
  await control(page)
  await choose(page, 1280, 'Clipboard', SEND)
  await reads(page, '.pk-tab-message', 'Sent')
  await sleep(3000)
  assert.equal(await textOf(page, '.pk-tab-message'), 'Sent')
  await page.waitFor(`document.querySelector('.pk-tab-message').textContent === ''`, { ms: 2000 })
})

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
