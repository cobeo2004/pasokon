// What the full tab's menus do, at every width the tab is checked at.

import assert from 'node:assert/strict'
import { setTimeout as sleep } from 'node:timers/promises'
import { check, control, count, focused, focusIsCanvas, LIVE, reads, sent, shown, textOf, until, LOST } from './harness.mjs'
import { button, choose, CHORDS, COPY, EXTERNAL, GROUPS, labels, line, listed, open, openList, press, questionShown, row, SEND, WIDTHS } from './tab-page.mjs'

const SENT = "Sent. It stays on that computer's clipboard after you hand back."

for (const width of WIDTHS) {
  const tab = { page: 'tab', width }

  for (const [scenario, chords] of Object.entries(CHORDS)) {
    check(`each Send keys item of ${scenario} sends exactly its chord (${width})`, { ...tab, scenario }, async (page) => {
      await control(page)
      await open(page, 'Send keys')
      assert.deepEqual(await labels(page), chords.map(([label]) => label))
      await page.act({ key: 'Escape' })
      for (const [label, expected] of chords) {
        await page.clearCalls()
        await choose(page, 'Send keys', label)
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
    await open(page, 'Clipboard')
    const clipboard = async () => (await listed(page)).filter(([label]) => label === SEND || label === COPY)
    assert.deepEqual(await clipboard(), [[SEND, 'Take control first', true], [COPY, 'Take control first', true]])
    await press(page, row(SEND))
    await page.act({ key: 'Escape' })
    assert.equal(count(await page.calls(), 'clipboard.send'), 0)

    await control(page)
    await page.act({ hold: 'clipboard.send' })
    await choose(page, 'Clipboard', SEND)
    assert.equal(await focusIsCanvas(page), true, 'typing goes on in the picture')
    await open(page, 'Clipboard')
    assert.deepEqual(await clipboard(), [[SEND, 'Working…', true], [COPY, 'Working…', true]])
    await page.act({ key: 'Escape' })
    await page.act({ release: 'clipboard.send' })
    await reads(page, '.pk-tab-message', SENT)
    await choose(page, 'Clipboard', COPY)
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
    await open(page, 'More')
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
    await choose(page, 'More', 'Reset…')
    await reads(page, '.pk-tab-question .pk-confirm p', 'Reset app? Everything on it is erased and it starts fresh.')
    assert.equal(await focused(page), 'Cancel')
    await page.act({ key: 'Escape' })
    assert.equal(await questionShown(page), false)
    assert.equal(await focused(page), 'More')
    assert.deepEqual(await runs(), [])
    await choose(page, 'More', 'Reset…')
    await page.act({ key: 'Tab' })
    await page.act({ key: 'Enter' })
    await until('the reset', async () => (await runs()).length)
    assert.deepEqual(await runs(), [{ spaceId: 'app', op: 'reset' }])
  })

  check(`a question about a computer that has gone is withdrawn (${width})`, tab, async (page) => {
    await page.waitFor(LIVE)
    await choose(page, 'More', 'Reset…')
    await page.act({ fixture: { name: 'fixture.set', input: { name: 'unknown-space' } } })
    await reads(page, '.pk-tab-nothing', 'This computer no longer exists.')
    assert.equal(await questionShown(page), false)
    assert.equal(count(await page.calls(), 'space.run'), 0)
  })

  check(`a Snapshot leaves an open menu open, with its focus (${width})`, tab, async (page) => {
    await page.waitFor(LIVE)
    await open(page, 'Send keys')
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
    for (const group of GROUPS) {
      await open(page, group)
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

check('Enter held on Send keys opens the menu and sends nothing', { page: 'tab' }, async (page) => {
  await control(page)
  await page.evaluate(`(${button('Send keys')}).focus()`)
  await page.clearCalls()
  await page.act({ down: 'Enter' })
  for (let i = 0; i < 6; i++) await page.act({ repeat: 'Enter' })
  await page.act({ up: 'Enter' })
  await sleep(400)
  assert.equal(await openList(page), true)
  assert.equal(await focused(page), 'Ctrl+W')
  assert.equal(count(await page.calls(), 'viewer.input'), 0)
})

check('a result goes after four seconds', { page: 'tab' }, async (page) => {
  await control(page)
  await choose(page, 'Clipboard', SEND)
  await reads(page, '.pk-tab-message', SENT)
  await sleep(3000)
  assert.equal(await textOf(page, '.pk-tab-message'), SENT)
  await page.waitFor(`document.querySelector('.pk-tab-message').textContent === ''`, { ms: 2000 })
})

check('in control with the picture elsewhere, nothing says to take control', { page: 'tab' }, async (page) => {
  await control(page)
  await page.act({ fixture: { name: 'fixture.act', input: { do: 'end', why: 'displaced' } } })
  await page.waitFor(`document.querySelector('.pk-overlay').hidden === false`)
  for (const group of ['Clipboard', 'Send keys']) {
    await open(page, group)
    assert.deepEqual([...new Set((await listed(page)).map(([, why, off]) => `${why}, ${off}`))], ["The picture isn't live here, true"], group)
    await page.act({ key: 'Escape' })
  }
})

check('a clipboard result for a computer no longer shown is not said', { page: 'tab' }, async (page) => {
  await control(page)
  await page.act({ hold: 'clipboard.send' })
  await choose(page, 'Clipboard', SEND)
  await page.act({ file: '{"version":1,"spaceId":"docs"}' })
  await reads(page, '.pk-tab-name', 'docs')
  // A line put there and taken away again at once would pass a look afterwards.
  await page.evaluate(`(() => {
    window.said = []
    new MutationObserver((found) => found.forEach((one) => one.addedNodes.forEach((n) => window.said.push(n.textContent))))
      .observe(document.querySelector('.pk-tab-message'), { childList: true })
  })()`)
  await page.act({ release: 'clipboard.send' })
  await sleep(300)
  assert.equal(count(await page.calls(), 'clipboard.send'), 1)
  assert.deepEqual(await page.evaluate('window.said'), [])
  assert.equal(await textOf(page, '.pk-tab-message'), '')
})
