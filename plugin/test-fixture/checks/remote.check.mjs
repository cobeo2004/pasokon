// Remote computers: failed and connecting, their menu, control of one, and the form that adds one.

import assert from 'node:assert/strict'
import { setTimeout as sleep } from 'node:timers/promises'
import { check, control, count, focused, LIVE, openMenu, overPicture, reads, until, went } from './harness.mjs'
import { act, click, onShow } from './sidebar-steps.mjs'

const CONNECTING = 'Connecting…'
const UNANSWERED = 'The computer is not answering.'
const REFUSED = 'The computer refused the token.'
/** The longest the worker refuses a new computer with, and what the form adds to it. */
const NOT_SAVED = 'Orca could not save the token. If the computer is in the list, remove it, then try again.'

const ROW = '.pk-computer[data-id="far"]'
const NAME = { panel: '.pk-heading', tab: '.pk-tab-name' }
const FILE = (id) => `{"version":1,"spaceId":"${id}"}`
const OPTIONS = { panel: { page: 'panel' }, tab: { page: 'tab', file: FILE('far') } }

/** The remote `Build box` is on show. */
async function onFar(page, surface) {
  if (surface === 'panel') await page.act({ click: ROW })
  await reads(page, NAME[surface], 'Build box')
}

const buttonsOver = (page) => onShow(page, '.pk-overlay button')
const connect = (page, ms, trouble) => page.act(act({ do: 'connect', ms, trouble }))

for (const surface of ['panel', 'tab']) {
  const failed = { ...OPTIONS[surface], scenario: 'remote-failed' }

  check(`remote: Connect again by keyboard says Connecting… everywhere, then the picture is live (${surface})`, failed, async (page) => {
    await onFar(page, surface)
    await reads(page, '.pk-overlay-text', UNANSWERED)
    assert.deepEqual(await buttonsOver(page), ['Connect again'])
    await connect(page, 3000)
    await page.clearCalls()
    await page.act({ hold: 'space.run' })
    await page.evaluate(`${overPicture('Connect again')}.focus()`)
    await page.act({ key: 'Enter' })
    assert.deepEqual(await buttonsOver(page), [CONNECTING])
    assert.equal(await page.evaluate(`document.activeElement.getAttribute('aria-disabled')`), 'true')
    await page.act({ key: 'Enter' })
    await page.act({ release: 'space.run' })
    await reads(page, '.pk-overlay-text', CONNECTING)
    assert.deepEqual(await buttonsOver(page), [])
    // The button has gone, and the focus is on the computer's name.
    assert.equal(await focused(page), 'Build box')
    if (surface === 'tab') await reads(page, '.pk-tab-status', CONNECTING)
    else {
      await reads(page, '.pk-meta', `Remote · ${CONNECTING}`)
      await reads(page, `${ROW} .pk-computer-status`, CONNECTING)
      await page.act(openMenu)
      assert.deepEqual(await onShow(page, '.pk-menu-item small'), [CONNECTING])
      await page.act({ key: 'Escape' })
    }
    await page.waitFor(LIVE, { ms: 8000, what: 'the picture' })
    const calls = await page.calls()
    assert.deepEqual(
      calls.filter((call) => call.name === 'space.run').map((call) => call.input),
      [{ spaceId: 'far', op: 'start' }]
    )
    assert.equal(count(calls, 'external.prepare'), 0)
  })

  check(`remote: it fails again with another sentence, and then comes back by itself (${surface})`, failed, async (page) => {
    await onFar(page, surface)
    await connect(page, 500, REFUSED)
    await click(page, '.pk-overlay', 'Connect again')
    await reads(page, '.pk-overlay-text', REFUSED)
    assert.deepEqual(await buttonsOver(page), ['Connect again'])
    await page.act(act({ do: 'status', spaceId: 'far', status: { kind: 'running' } }))
    await page.waitFor(LIVE, { ms: 8000, what: 'the picture' })
    assert.equal(count(await page.calls(), 'space.run'), 1)
  })

  check(`remote: a start that fails at once shows Connecting… for about a second, then the button again (${surface})`, failed, async (page) => {
    await onFar(page, surface)
    await connect(page, 0, UNANSWERED)
    await page.clearCalls()
    await page.evaluate(`(window.__pressed = ${overPicture('Connect again')}).focus()`)
    const held = () => page.evaluate(`[document.activeElement === window.__pressed, window.__pressed.textContent]`)
    const from = Date.now()
    await page.act({ key: 'Enter' })
    await sleep(300)
    await page.act({ key: 'Enter' })
    assert.deepEqual(await held(), [true, CONNECTING])
    assert.equal(await page.evaluate(`window.__pressed.getAttribute('aria-disabled')`), 'true')
    await reads(page, '.pk-overlay-text', UNANSWERED)
    await until('the button again', async () => (await held())[1] === 'Connect again')
    const took = Date.now() - from
    assert.ok(took >= 1000 && took < 3000, `${took} ms`)
    assert.deepEqual(await held(), [true, 'Connect again'])
    assert.equal(count(await page.calls(), 'space.run'), 1)
  })

  check(`remote: take control, type and hand back (${surface})`, { ...OPTIONS[surface], scenario: 'with-remote' }, async (page) => {
    await onFar(page, surface)
    await control(page)
    await page.act({ type: 'ls' })
    await until('the typing', async () => (await went(page)).length >= 4)
    assert.deepEqual(await went(page), ['KeyL+', 'KeyL-', 'KeyS+', 'KeyS-'])
    await page.act({ click: '.pk-hand-back' })
    await page.act({ click: '.pk-send' })
    await reads(page, '.pk-strip-text', 'No agent active')
    const back = (await page.calls()).find((call) => call.name === 'lease.handBack')
    assert.equal(back.input.spaceId, 'far')
  })
}

check('remote: the sidebar’s More has only Remove…, which keeps the computer running', { scenario: 'with-remote' }, async (page) => {
  await onFar(page, 'panel')
  await page.act(openMenu)
  assert.deepEqual(await onShow(page, '.pk-menu-item > span'), ['Remove…'])
  await page.act({ key: 'Enter' })
  await reads(page, '.pk-actions-box .pk-confirm p', 'This removes it from pasokon. The remote computer keeps running.')
  assert.equal(await focused(page), 'Cancel')
})

check('remote: a focus on More goes to the name as the sidebar moves to a remote computer', { scenario: 'with-remote' }, async (page) => {
  await reads(page, '.pk-heading', 'app')
  await page.evaluate(`document.querySelector('.pk-menu > button').focus()`)
  await page.act({ fixture: { name: 'space.run', input: { spaceId: 'app', op: 'delete' } } })
  await reads(page, '.pk-heading', 'Build box')
  assert.equal(await focused(page), 'Build box')
})

check('remote: the tab has no More button, and its other menus as before', { page: 'tab', scenario: 'with-remote' }, async (page) => {
  const menus = () => onShow(page, '.pk-tab-menus .pk-menu > button')
  await reads(page, '.pk-tab-name', 'app')
  assert.deepEqual(await menus(), ['Clipboard', 'Send keys', 'More'])
  await page.evaluate(`[...document.querySelectorAll('.pk-menu > button')].at(-1).focus()`)
  await page.act({ file: FILE('far') })
  await reads(page, '.pk-tab-name', 'Build box')
  assert.deepEqual(await menus(), ['Clipboard', 'Send keys'])
  assert.equal(await focused(page), 'Build box')
  await page.act({ file: FILE('app') })
  await reads(page, '.pk-tab-name', 'app')
  assert.deepEqual(await menus(), ['Clipboard', 'Send keys', 'More'])
})

/** What of the New computer part does not fit the sidebar: how far the page scrolls, and what sticks out. */
const cutOff = (page) =>
  page.evaluate(`(() => {
    const past = [...document.querySelectorAll('.pk-new *')].filter((n) =>
      n.getClientRects().length &&
      (n.getBoundingClientRect().right > innerWidth + 0.5 || (n.tagName !== 'INPUT' && n.clientWidth > 0 && n.scrollWidth > n.clientWidth)))
    return [Math.max(0, document.documentElement.scrollWidth - innerWidth), past.map((n) => n.className || n.tagName)]
  })()`)
const FITS = [0, []]
const values = (page) => page.evaluate(`['name', 'address', 'token'].map((id) => document.querySelector('#pk-new-' + id).value)`)
const heard = (page, text) =>
  page.evaluate(`[...document.querySelectorAll('[role="status"], [aria-live]')].some((n) => n.textContent === ${JSON.stringify(text)})`)

/** The form, filled in for a remote computer and sent, which is answered after 1.5 s. */
async function add(page, trouble) {
  await click(page, '.pk-new', 'New computer')
  await page.act({ click: '#pk-where-remote' })
  assert.deepEqual(await onShow(page, '#pk-new-address-hint'), ['Linux computers only for now.'])
  assert.deepEqual(await cutOff(page), FITS)
  for (const [id, text] of [['name', 'Far box'], ['address', 'https://box.example'], ['token', 'tok-1']]) {
    await page.act({ click: `#pk-new-${id}` })
    await page.act({ type: text })
  }
  await connect(page, 1500, trouble)
  await click(page, '.pk-new', 'Create')
  await reads(page, '.pk-new .pk-button--primary', CONNECTING)
  assert.deepEqual(await onShow(page, '.pk-wait'), ['This can take up to a minute.'])
  assert.equal(await heard(page, `${CONNECTING} This can take up to a minute.`), true)
  assert.deepEqual(await cutOff(page), FITS)
}

check('remote: a computer that takes a while to add is then shown (280 px)', { scenario: 'with-remote' }, async (page) => {
  await add(page)
  await reads(page, '.pk-heading', 'Far box')
  await reads(page, '.pk-meta', 'Remote · Running')
  assert.deepEqual(await onShow(page, '.pk-form'), [])
  await page.waitFor(LIVE, { ms: 8000, what: 'the picture' })
})

check('remote: a refused one keeps name and address and asks for the token again (280 px)', { scenario: 'with-remote' }, async (page) => {
  await add(page, NOT_SAVED)
  await reads(page, '.pk-new .pk-refused', `${NOT_SAVED} Enter the token again.`)
  assert.deepEqual(await values(page), ['Far box', 'https://box.example', ''])
  assert.deepEqual(await onShow(page, '.pk-new .pk-button--primary'), ['Create'])
  assert.deepEqual(await onShow(page, '.pk-wait'), [])
  assert.deepEqual(await cutOff(page), FITS)
  await sleep(100)
  assert.equal(await page.evaluate(`document.querySelectorAll('.pk-computer').length`), 3)
})
