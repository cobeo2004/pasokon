// Handing back: the releases first, then the note.

import assert from 'node:assert/strict'
import { setTimeout as sleep } from 'node:timers/promises'
import { check, YOURS, LIVE, textOf, shown, reads, focused, count, short, picture, control } from './harness.mjs'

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
