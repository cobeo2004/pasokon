// A picture that ends or stalls, and getting it back.

import assert from 'node:assert/strict'
import { setTimeout as sleep } from 'node:timers/promises'
import { check, LIVE, textOf, reads } from './harness.mjs'

const takeOvers = (calls) => calls.filter((call) => call.name === 'viewer.open').map((call) => call.input.takeOver)

for (const [kind, text] of [['panel', 'Live in the full tab'], ['tab', 'Live in another view']]) {
  check(`a displaced ${kind} takes nothing back, and Show here brings the picture back at once`, { page: kind }, async (page) => {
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

check('a Start in flight stays with its Space', { page: 'tab' }, async (page) => {
  const button = '.pk-overlay .pk-actions button'
  const show = (spaceId) => page.act({ file: JSON.stringify({ version: 1, spaceId }) })
  await page.waitFor(LIVE)
  for (const spaceId of ['app', 'docs']) await page.act({ fixture: { name: 'space.run', input: { spaceId, op: 'stop' } } })
  await reads(page, button, 'Start')
  await page.act({ hold: 'space.run' })
  await page.act({ click: button })
  await reads(page, button, 'Starting…')
  await show('docs')
  await reads(page, button, 'Start')
  await page.act({ click: button })
  await reads(page, button, 'Starting…')
  await show('app')
  await reads(page, button, 'Starting…')
  await page.act({ release: 'space.run' })
})
