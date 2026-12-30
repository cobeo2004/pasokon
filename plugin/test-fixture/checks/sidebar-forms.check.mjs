// Setup, Start one and New computer: what each button sends, and what a new Snapshot leaves alone.

import assert from 'node:assert/strict'
import { setTimeout as sleep } from 'node:timers/promises'
import { textOf, shown, reads, until } from './harness.mjs'
import { act, active, asked, both, button, click, isOff, onShow, refuse, scenario } from './sidebar-steps.mjs'

const HEADING = '.pk-setup .pk-part-heading'
const TOKEN = 'tok-9f3a7c21'
const made = { name: 'space.create' }
/** One computer running, so there is room for another. The default scenario has none. */
const ROOM = { scenario: 'status-running' }
const value = (page, id) => page.evaluate(`document.querySelector('#${id}').value`)
/** Empties the field's focus into place and types. */
const fill = async (page, id, text) => {
  await page.act({ click: `#${id}` })
  await page.act({ type: text })
}
const openForm = async (page) => {
  await click(page, '.pk-new', 'New computer')
  await page.waitFor(`document.activeElement.id === 'pk-new-name'`, { what: 'focus on Name' })
}

both('setup: Copy, the check’s action and Check again each send their one request', { scenario: 'blocked-setup' }, async (page) => {
  await reads(page, HEADING, "pasokon isn't ready yet")
  await page.clearCalls()

  await click(page, '.pk-check[data-id="sidecar"]', 'Copy')
  await page.waitFor(`document.querySelector('.pk-check[data-id="sidecar"] button').textContent === 'Copied'`)
  assert.deepEqual(await asked(page), [['setup.copyCommand', { check: 'sidecar' }]])

  await page.clearCalls()
  await click(page, '.pk-check[data-id="image"]', 'Download image')
  await sleep(300)
  assert.deepEqual(await asked(page), [['setup.run', { check: 'image' }]])

  await page.clearCalls()
  await click(page, '.pk-setup .pk-foot', 'Check again')
  await sleep(300)
  assert.deepEqual(await asked(page), [['setup.recheck', null]])
  await page.waitFor(`document.querySelector('.pk-check[data-id="sidecar"] button').textContent === 'Copy'`, { ms: 8000, what: 'Copy again' })
})

both('setup: a Snapshot keeps the focus, and no picture, New computer or Start one shows', { scenario: 'blocked-setup' }, async (page) => {
  await reads(page, HEADING, "pasokon isn't ready yet")
  await page.evaluate(`document.querySelector('.pk-check[data-id="image"] > button').focus()`)
  await page.act(scenario('blocked-setup'))
  await sleep(300)
  assert.equal(await active(page), 'Download image')
  assert.deepEqual(
    [await shown(page, '.pk-canvas'), await shown(page, '.pk-new'), await shown(page, '.pk-start-one')],
    [false, false, false]
  )
})

both('setup: a download shows a bar and its percent, and its button is off', { scenario: 'downloading' }, async (page) => {
  await page.waitFor(`document.querySelector('.pk-check[data-id="image"] progress') !== null`)
  assert.equal(await textOf(page, '.pk-check[data-id="image"] .pk-percent'), '42%')
  assert.equal(await isOff(page, '.pk-check[data-id="image"]', 'Download image'), true)
  await page.clearCalls()
  await click(page, '.pk-check[data-id="image"]', 'Download image')
  await sleep(300)
  assert.deepEqual(await asked(page), [])
})

both('setup: without contact every button is off and sends nothing', { scenario: 'blocked-setup' }, async (page) => {
  await reads(page, HEADING, "pasokon isn't ready yet")
  await page.act(act({ do: 'offline' }))
  await reads(page, HEADING, 'Lost contact with pasokon. Trying again…')
  await page.clearCalls()
  for (const [scope, label] of [
    ['.pk-check[data-id="sidecar"]', 'Copy'],
    ['.pk-check[data-id="image"]', 'Download image'],
    ['.pk-setup .pk-foot', 'Check again']
  ]) {
    assert.equal(await isOff(page, scope, label), true, label)
    await click(page, scope, label)
  }
  await sleep(300)
  assert.deepEqual(await asked(page), [])
})

both('Start one sends the focused workspace’s computer once, and shows it', { scenario: 'empty' }, async (page) => {
  await page.waitFor(`document.querySelector('.pk-start-one').getClientRects().length > 0`)
  await page.clearCalls()
  await click(page, '.pk-start-one', 'Start one')
  await reads(page, '.pk-heading', 'app')
  await sleep(300)
  assert.deepEqual(await asked(page), [['space.create', { name: 'app', workspaceId: 'ws-app', source: { kind: 'docker' } }]])
  assert.equal(await shown(page, '.pk-start-one'), false)
})

both('a press on Start one that the workspace changes under starts nothing', { scenario: 'empty' }, async (page) => {
  const found = await button(page, '.pk-start-one', 'Start one')
  const at = await page.evaluate(`(() => { const box = document.querySelector('${found}').getBoundingClientRect()
    return [box.x + box.width / 2, box.y + box.height / 2] })()`)
  await page.evaluate(`window.clicks = 0; document.querySelector('${found}').addEventListener('click', () => window.clicks++)`)
  await page.clearCalls()
  await page.act({ mousedown: at })
  await page.act(scenario('markup-in-workspace'))
  await sleep(200)
  await page.act({ mouseup: at })
  assert.equal(await page.evaluate('window.clicks'), 1, 'the click reached the same button')
  await sleep(300)
  assert.deepEqual(await asked(page), [])
})

both('New computer: Create on Docker sends one request, closes and shows it', ROOM, async (page) => {
  await openForm(page)
  await page.act({ type: '  Scratch  ' })
  await page.clearCalls()
  await click(page, '.pk-form', 'Create')
  await reads(page, '.pk-heading', 'Scratch')
  await sleep(300)
  assert.deepEqual(await asked(page), [[made.name, { name: 'Scratch', workspaceId: null, source: { kind: 'docker' } }]])
  assert.equal(await shown(page, '.pk-form'), false)
})

both('New computer: a remote one sends the address and token, and the token is nowhere after', ROOM, async (page) => {
  await openForm(page)
  await page.act({ type: 'Far box' })
  await page.act({ click: '#pk-where-remote' })
  await fill(page, 'pk-new-address', 'https://box.example')
  await fill(page, 'pk-new-token', TOKEN)
  await page.clearCalls()
  await click(page, '.pk-form', 'Create')
  await reads(page, '.pk-heading', 'Far box')
  await sleep(300)
  assert.deepEqual(await asked(page), [
    [made.name, { name: 'Far box', workspaceId: null, source: { kind: 'remote', url: 'https://box.example', token: TOKEN } }]
  ])
  const left = await page.evaluate(`[
    document.documentElement.outerHTML.includes('${TOKEN}'),
    [...document.querySelectorAll('input')].some((n) => n.value.includes('${TOKEN}')),
    JSON.stringify([localStorage, sessionStorage]).includes('${TOKEN}')
  ]`)
  assert.deepEqual(left, [false, false, false])
})

both('New computer: a refusal keeps name and address, and asks for the token again', ROOM, async (page) => {
  await openForm(page)
  await page.act({ type: 'Far box' })
  await page.act({ click: '#pk-where-remote' })
  await fill(page, 'pk-new-address', 'https://box.example')
  await fill(page, 'pk-new-token', TOKEN)
  await page.act(refuse('invalid_input', 'That address did not answer.'))
  await page.clearCalls()
  await click(page, '.pk-form', 'Create')
  await reads(page, '.pk-form .pk-refused', 'That address did not answer. Enter the token again.')
  assert.deepEqual(
    [await value(page, 'pk-new-name'), await value(page, 'pk-new-address'), await value(page, 'pk-new-token')],
    ['Far box', 'https://box.example', '']
  )
  assert.equal((await asked(page)).length, 1)
})

both('New computer: what is wrong shows under its field, the first gets the focus, and nothing is sent', ROOM, async (page) => {
  await openForm(page)
  await page.act({ click: '#pk-where-remote' })
  await fill(page, 'pk-new-address', 'http://box.example')
  await page.clearCalls()
  await click(page, '.pk-form', 'Create')
  assert.deepEqual(await onShow(page, '.pk-field-error'), [
    'Give it a name.',
    'Enter an address that starts with https://. http:// works only for this Mac.',
    'Enter the token.'
  ])
  assert.equal(await page.evaluate('document.activeElement.id'), 'pk-new-name')
  assert.equal(await page.evaluate(`document.activeElement.getAttribute('aria-describedby')`), 'pk-new-name-error')
  assert.deepEqual(await asked(page), [])
})

both('New computer: a name over 60 characters goes in whole, is refused by its field and not sent', ROOM, async (page) => {
  await openForm(page)
  await page.act({ type: 'n'.repeat(61) })
  await page.clearCalls()
  await click(page, '.pk-form', 'Create')
  assert.deepEqual(await onShow(page, '.pk-field-error'), ['Use at most 60 characters.'])
  assert.equal((await value(page, 'pk-new-name')).length, 61)
  assert.deepEqual(await asked(page), [])
})

both('New computer: Escape and Cancel close it, send nothing and keep nothing', ROOM, async (page) => {
  for (const leave of [{ key: 'Escape' }, 'Cancel']) {
    await openForm(page)
    await page.act({ type: 'Left behind' })
    await page.act({ click: '#pk-where-remote' })
    await fill(page, 'pk-new-token', TOKEN)
    await page.clearCalls()
    if (leave === 'Cancel') await click(page, '.pk-form', 'Cancel')
    else await page.act(leave)
    assert.equal(await shown(page, '.pk-form'), false)
    assert.equal(await active(page), 'New computer')
    assert.deepEqual([await value(page, 'pk-new-name'), await value(page, 'pk-new-token')], ['', ''])
    assert.deepEqual(await asked(page), [])
  }
})

both('New computer: a Snapshot while typing keeps the text, the caret and the focus', ROOM, async (page) => {
  await openForm(page)
  await page.act({ type: 'Scratch' })
  for (let i = 0; i < 3; i++) await page.act({ key: 'ArrowLeft' })
  const where = () =>
    page.evaluate(`(() => { const n = document.activeElement; return [n.id, n.value, n.selectionStart, n.selectionEnd] })()`)
  assert.deepEqual(await where(), ['pk-new-name', 'Scratch', 4, 4])
  for (const name of ['orphans', 'six-computers', 'not-ready', 'agent-working']) {
    await page.act(scenario(name))
    await sleep(250)
    assert.deepEqual(await where(), ['pk-new-name', 'Scratch', 4, 4], name)
    assert.equal(await shown(page, '.pk-form'), true, name)
  }
  await page.act({ type: '-' })
  assert.deepEqual(await where(), ['pk-new-name', 'Scra-tch', 5, 5])
})

both('New computer: while the answer is out, Create reads Creating… and sends once', ROOM, async (page) => {
  await openForm(page)
  await page.act({ type: 'Slow' })
  await page.clearCalls()
  await page.act({ hold: 'space.create' })
  await click(page, '.pk-form', 'Create')
  assert.equal(await isOff(page, '.pk-form', 'Creating…'), true)
  await click(page, '.pk-form', 'Creating…')
  await page.act({ release: 'space.create' })
  await reads(page, '.pk-heading', 'Slow')
  await until('one create', async () => (await asked(page)).length === 1)
})

both('New computer: Cancel while pasokon is not ready leaves the focus on Setup’s heading', ROOM, async (page) => {
  await openForm(page)
  await page.act(act({ do: 'health', like: 'not-ready' }))
  await page.waitFor(`document.querySelector('.pk-setup').hidden === false`)
  await page.act({ key: 'Escape' })
  assert.equal(await shown(page, '.pk-form'), false)
  assert.equal(await page.evaluate(`document.activeElement === document.querySelector('${HEADING}')`), true)
})
