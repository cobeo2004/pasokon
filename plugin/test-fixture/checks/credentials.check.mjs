// The Credentials view in a real browser: by keyboard alone, Show and Hide, and where a secret may
// be. Every value is made up. No assertion prints one: each compares a boolean or a count.

import assert from 'node:assert/strict'
import { setTimeout as sleep } from 'node:timers/promises'
import { check, scenario, until } from './harness.mjs'

const NAMED = `(n.getAttribute('aria-label') ?? n.textContent)`
const button = (name) => `n.tagName === 'BUTTON' && ${NAMED} === ${JSON.stringify(name)}`
const field = (id) => `n.id === ${JSON.stringify(`pk-cred-${id}`)}`
const HEADING = `n.id === 'pk-credentials-title'`

const focusIs = (page, is) => page.evaluate(`(() => { const n = document.activeElement; return Boolean(${is}) })()`)
const focusWait = (page, is) => page.waitFor(`(() => { const n = document.activeElement; return Boolean(${is}) })()`)
const onShow = (page, selector) =>
  page.evaluate(`[...document.querySelectorAll(${JSON.stringify(selector)})].filter((n) => n.getClientRects().length).map((n) => n.textContent)`)
const names = (page) => onShow(page, '.pk-credential-name')
const said = (page) => page.evaluate(`document.querySelector('.pk-news').textContent`)

/** Tab, or Shift+Tab, until the focus is there. */
async function tabTo(page, is, back = false) {
  for (let i = 0; i < 60; i++) {
    if (await focusIs(page, is)) return
    await page.act({ key: back ? 'Shift+Tab' : 'Tab' })
  }
  throw new Error(`Tab never reached: ${is}`)
}

const enter = async (page, is) => (await tabTo(page, is), await page.act({ key: 'Enter' }))
const fill = async (page, id, text) => (await tabTo(page, field(id)), await page.act({ type: text }))

async function openView(page) {
  await page.waitFor(`document.querySelector('.pk-credentials-open')?.getClientRects().length > 0`)
  await enter(page, `n.classList.contains('pk-credentials-open')`)
  await focusWait(page, HEADING)
  await page.waitFor(`document.querySelector('.pk-credentials-list p, .pk-credential-name') !== null`)
}

/** Whether the text is anywhere in the markup, and in the accessibility tree. */
const inMarkup = (page, text) => page.evaluate(`document.documentElement.outerHTML.includes(${JSON.stringify(text)})`)
const inTree = async (page, text) => (await page.accessibility()).includes(text)
const valueIs = (page, id, text) => page.evaluate(`document.querySelector('#pk-cred-${id}').value === ${JSON.stringify(text)}`)
const typeOf = (page, id) => page.evaluate(`document.querySelector('#pk-cred-${id}').type`)

const PASSWORD = 'made-up-password-1'
const TOTP = 'MADEUPABCDEFGH234567'

async function editStaging(page) {
  await openView(page)
  await enter(page, button('Edit Staging login'))
  await focusWait(page, field('name'))
}

const KINDS = [
  {
    name: 'Kbd login',
    down: 0,
    secrets: ['made-up-kbd-password', 'MADEUPKBDSECRETAAAA'],
    fill: async (page) => {
      await fill(page, 'addresses', 'https://example.com')
      await fill(page, 'password', 'made-up-kbd-password')
      await fill(page, 'totp', 'MADEUPKBDSECRETAAAA')
    }
  },
  {
    name: 'Kbd key',
    down: 1,
    secrets: ['made-up-kbd-token'],
    fill: async (page) => {
      await fill(page, 'hosts', 'api.example.com')
      await fill(page, 'token', 'made-up-kbd-token')
    }
  },
  {
    name: 'Kbd settings',
    down: 2,
    secrets: ['made-up-kbd-setting'],
    fill: async (page) => {
      await tabTo(page, `n.id.startsWith('pk-cred-setting-') && n.id.endsWith('-name')`)
      await page.act({ type: 'API_TOKEN' })
      await tabTo(page, `n.id.startsWith('pk-cred-setting-') && n.id.endsWith('-value')`)
      await page.act({ type: 'made-up-kbd-setting' })
    }
  }
]

check('credentials: one of each kind is made, edited and deleted by keyboard alone', { scenario: 'vault-empty' }, async (page) => {
  await openView(page)
  for (const { name, down, secrets, fill: fillKind } of KINDS) {
    await enter(page, button('New credential'))
    await focusWait(page, field('name'))
    await page.act({ type: name })
    await tabTo(page, `n.name === 'pk-cred-kind'`, true)
    for (let i = 0; i < down; i++) await page.act({ key: 'ArrowDown' })
    await fillKind(page)
    await page.act({ key: 'Enter' })
    await until(`${name} in the list`, async () => (await names(page)).includes(name))
    assert.equal(await said(page), `${name} saved`)
    assert.equal(await focusIs(page, HEADING), true, name)

    await enter(page, button(`Edit ${name}`))
    await focusWait(page, field('name'))
    await fill(page, 'notes', 'made-up note')
    await enter(page, button('Save'))
    await until(`${name} saved again`, async () => (await names(page)).includes(name))

    await enter(page, button(`Delete ${name}…`))
    await focusWait(page, button('Cancel'))
    await enter(page, button('Delete'))
    await until(`${name} gone`, async () => !(await names(page)).includes(name))
    assert.equal(await said(page), `${name} deleted`)
    assert.equal(await focusIs(page, HEADING), true, name)
    for (const secret of secrets) assert.equal(await inMarkup(page, secret), false, name)
  }
})

check('credentials: Show and Hide, and a secret is in the markup never and in the tree only while shown', { scenario: 'vault-some' }, async (page) => {
  await editStaging(page)
  assert.deepEqual([await inMarkup(page, PASSWORD), await inTree(page, PASSWORD)], [false, false])

  await enter(page, button('Show password'))
  await page.waitFor(`document.querySelector('#pk-cred-password').type === 'text'`)
  assert.deepEqual([await valueIs(page, 'password', PASSWORD), await inMarkup(page, PASSWORD), await inTree(page, PASSWORD)], [true, false, true])

  await enter(page, button('Show authenticator secret'))
  await page.waitFor(`document.querySelector('#pk-cred-totp').type === 'text'`)
  assert.deepEqual([await valueIs(page, 'password', ''), await typeOf(page, 'password')], [true, 'password'])
  assert.deepEqual([await inTree(page, PASSWORD), await inTree(page, TOTP), await inMarkup(page, TOTP)], [false, true, false])

  await enter(page, button('Hide authenticator secret'))
  assert.deepEqual([await valueIs(page, 'totp', ''), await inTree(page, TOTP), await said(page)], [true, false, 'Authenticator secret hidden'])

  // A typed one stays in its masked field, which the tree does not read out.
  await fill(page, 'password', 'made-up-typed-one')
  assert.deepEqual([await inTree(page, 'made-up-typed-one'), await inMarkup(page, 'made-up-typed-one')], [false, false])
})

check('credentials: window blur, a hidden page and logs each hide or empty what is shown', { scenario: 'vault-some' }, async (page) => {
  await editStaging(page)
  for (const leave of [
    `window.dispatchEvent(new Event('blur'))`,
    `Object.defineProperty(document, 'visibilityState', { configurable: true, value: 'hidden' }); document.dispatchEvent(new Event('visibilitychange'))`
  ]) {
    await enter(page, button('Show password'))
    await page.waitFor(`document.querySelector('#pk-cred-password').type === 'text'`)
    await page.evaluate(leave)
    assert.deepEqual([await typeOf(page, 'password'), await valueIs(page, 'password', ''), await inTree(page, PASSWORD)], ['password', true, false], leave)
    await page.evaluate(`delete document.visibilityState`)
  }

  await enter(page, button('Show password'))
  await page.waitFor(`document.querySelector('#pk-cred-password').type === 'text'`)
  await page.act({ click: '.pk-menu > button' })
  await page.evaluate(`[...document.querySelectorAll('.pk-menu-item')].find((n) => n.firstElementChild.textContent === 'Logs').click()`)
  await page.waitFor(`document.querySelector('.pk-logs-box')?.textContent`)
  assert.deepEqual([await onShow(page, '.pk-credential-form'), await valueIs(page, 'password', ''), await inTree(page, PASSWORD)], [[], true, false])
})

check('credentials: what is shown is hidden after 30 seconds', { scenario: 'vault-some' }, async (page) => {
  await editStaging(page)
  await enter(page, button('Show password'))
  await page.waitFor(`document.querySelector('#pk-cred-password').type === 'text'`)
  await sleep(28_000)
  assert.equal(await typeOf(page, 'password'), 'text')
  await page.waitFor(`document.querySelector('#pk-cred-password').type === 'password'`, { ms: 5000 })
  assert.deepEqual([await valueIs(page, 'password', ''), await inTree(page, PASSWORD)], [true, false])
})

check('credentials: Undo does not give a fetched value back, and a paste takes one line', { scenario: 'vault-some' }, async (page) => {
  await editStaging(page)
  const undo = () => page.evaluate(`document.execCommand('undo')`)
  // Typed and deleted, so that Undo has something to do, and it is seen to do it.
  await fill(page, 'password', 'abc')
  for (let i = 0; i < 3; i++) await page.act({ key: 'Backspace' })
  await undo()
  assert.equal(await valueIs(page, 'password', ''), false, 'Undo works here')
  await page.evaluate(`document.querySelector('#pk-cred-password').select()`)
  await page.act({ key: 'Backspace' })
  assert.equal(await valueIs(page, 'password', ''), true)
  await enter(page, button('Show password'))
  await page.waitFor(`document.querySelector('#pk-cred-password').value !== ''`)
  assert.equal(await valueIs(page, 'password', PASSWORD), true, 'the saved one was fetched')
  await enter(page, button('Hide password'))
  await tabTo(page, field('password'), true)
  for (let i = 0; i < 8; i++) {
    await undo()
    assert.equal(await page.evaluate(`document.querySelector('#pk-cred-password').value.includes('made-up')`), false, `undo ${i + 1}`)
  }

  const paste = (text) =>
    page.evaluate(`(() => {
      const data = new DataTransfer()
      data.setData('text/plain', ${JSON.stringify(text)})
      const input = document.querySelector('#pk-cred-password')
      input.select()
      input.dispatchEvent(new ClipboardEvent('paste', { clipboardData: data, bubbles: true, cancelable: true }))
    })()`)
  await paste('made-up-pasted\r\n')
  assert.equal(await valueIs(page, 'password', 'made-up-pasted'), true)
  await paste('made-up-first\nmade-up-second')
  assert.equal(await valueIs(page, 'password', 'made-up-pasted'), true)
  assert.deepEqual(await onShow(page, '#pk-cred-password-error'), ['Values can have only one line.'])
  assert.equal(await inMarkup(page, 'made-up-pasted'), false)
})

const sideways = (page) => page.evaluate(`document.documentElement.scrollWidth - document.documentElement.clientWidth`)

for (const name of ['vault-some', 'vault-markup']) {
  check(`credentials: nothing scrolls sideways at 240 px, and markup is text (${name})`, { scenario: name, width: 240 }, async (page) => {
    await openView(page)
    assert.equal(await sideways(page), 0, 'the list')
    await enter(page, `n.tagName === 'BUTTON' && ${NAMED}.startsWith('Delete ')`)
    assert.equal(await sideways(page), 0, 'the question')
    await enter(page, button('Cancel'))
    await enter(page, button('New credential'))
    await focusWait(page, field('name'))
    for (let kind = 0; kind < 3; kind++) {
      assert.equal(await sideways(page), 0, `kind ${kind}`)
      await tabTo(page, `n.name === 'pk-cred-kind'`, true)
      await page.act({ key: 'ArrowDown' })
    }
    await enter(page, button('Cancel'))
    assert.equal(await page.evaluate(`document.querySelectorAll('.pk-credentials :is(img, script, b, i, u)').length`), 0)
    if (name === 'vault-markup') {
      const text = await page.evaluate(`document.querySelector('.pk-credentials').textContent`)
      for (const marked of ['<i>docs</i>', '<b>app</b>', '<b>api</b>.example.com', '<u>https://staging.example.com</u>']) {
        assert.equal(text.includes(marked), true, marked)
      }
    }
  })
}

check('credentials: with no vault there is nothing of it', { scenario: 'agent-working' }, async (page) => {
  await page.waitFor(`document.querySelector('.pk-new')?.getClientRects().length > 0`)
  assert.deepEqual([await onShow(page, '.pk-credentials-open'), await onShow(page, '.pk-credentials')], [[], []])
  // It comes with a vault, and goes with it.
  await page.act(scenario('vault-empty'))
  await page.waitFor(`document.querySelector('.pk-credentials-open').getClientRects().length > 0`)
  await page.act(scenario('agent-working'))
  await page.waitFor(`document.querySelector('.pk-credentials-open').getClientRects().length === 0`)
})
