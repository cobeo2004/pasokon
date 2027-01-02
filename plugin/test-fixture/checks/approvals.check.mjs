// The approval card in a real browser, in the sidebar and the tab: answers by keyboard and pointer,
// presses meant for something else, and what the card must leave alone. Every value is made up.

import assert from 'node:assert/strict'
import { check, control, fixture, went } from './harness.mjs'

const PAGES = [['sidebar', 'panel'], ['tab', 'tab']]
/** A little over the first second in which a new button takes no press. */
const SETTLED = 1100
const CARD = `document.querySelector('.pk-approval')`
const SHOWN = `Boolean(${CARD}?.getClientRects().length)`
const button = (label) =>
  `[...document.querySelectorAll('.pk-approval button')].find((b) => b.textContent === ${JSON.stringify(label)} && b.getClientRects().length)`
const off = (page, label) => page.evaluate(`${button(label)}.getAttribute('aria-disabled') === 'true'`)
const cardText = (page) => page.evaluate(`${CARD}.textContent`)

const ask = (page, more = {}) => page.act(fixture('fixture.act', { do: 'approval', spaceId: 'app', ...more }))
const vault = async (page) => (await page.worker.request('state.get')).vault
/** Each answer the page sent, as [which question, what, whether the page key came with it]. */
const answers = async (page) =>
  (await page.calls()).filter((c) => c.name === 'credential.answer').map((c) => [c.input.approvalId, c.input.answer, c.keyed === true])
const ready = async (page) => {
  await page.waitFor(SHOWN, { what: 'the card' })
  await page.act({ wait: SETTLED })
}

const middle = (page, expression) =>
  page.evaluate(`(() => {
    const node = ${expression}
    node.scrollIntoView({ block: 'nearest' })
    const box = node.getBoundingClientRect()
    return [box.x + box.width / 2, box.y + box.height / 2]
  })()`)
const click = async (page, label) => page.act({ click: await middle(page, button(label)) })
const under = (page, [x, y], expression) => page.evaluate(`document.elementFromPoint(${x}, ${y}) === ${expression}`)

async function tabTo(page, expression) {
  for (let i = 0; i < 60; i++) {
    if (await page.evaluate(`document.activeElement === ${expression}`)) return
    await page.act({ key: 'Tab' })
  }
  throw new Error(`Tab never reached: ${expression}`)
}

/** The sidebar may scroll down, never sideways, and nothing on show reaches past its sides. */
const noSideways = async (page, when) =>
  assert.deepEqual(
    await page.evaluate(`[document.documentElement.scrollWidth - innerWidth, [...document.querySelectorAll('body *')]
      .filter((n) => n.getClientRects().length && (n.getBoundingClientRect().left < -0.5 || n.getBoundingClientRect().right > innerWidth + 0.5))
      .map((n) => n.className || n.tagName)]`),
    [0, []],
    when
  )

const ALL_THREE = [
  ['made-up-approval-1', 'deny', true],
  ['made-up-approval-2', 'once', true],
  ['made-up-approval-3', 'session', true]
]

for (const [name, page_] of PAGES) {
  for (const how of ['keyboard', 'pointer']) {
    check(`approvals, ${name}: each answer by ${how}`, { page: page_, scenario: 'approval-three' }, async (page) => {
      for (const label of ['Deny', 'Allow once', 'Allow for this session']) {
        await ready(page)
        if (how === 'pointer') await click(page, label)
        else await tabTo(page, button(label)).then(() => page.act({ key: 'Enter' }))
      }
      await page.waitFor(`!(${SHOWN})`, { what: 'no card' })
      assert.deepEqual(await answers(page), ALL_THREE)
      assert.equal((await vault(page)).grants, 1)
    })
  }

  check(`approvals, ${name}: a double-click on Allow once with two waiting allows one`, { page: page_, scenario: 'vault-some' }, async (page) => {
    // Three for the computer on show, so that the next card stands just as this one does.
    const spaceId = page_ === 'tab' ? 'app' : 'docs'
    for (let i = 0; i < 3; i++) await ask(page, { spaceId })
    await ready(page)
    const at = await middle(page, button('Allow once'))
    await page.act({ click: at })
    assert.equal(await under(page, at, button('Allow once')), true, 'the next button is under the pointer')
    await page.act({ clickagain: at })
    // And a fresh click that soon, on whatever has come there.
    await page.act({ click: at })
    await page.act({ wait: 300 })
    assert.equal((await answers(page)).length, 1)
    assert.equal((await vault(page)).approvals.length, 2)
  })

  check(`approvals, ${name}: a card that arrives under a resting pointer takes no click at once`, { page: page_, scenario: 'vault-some' }, async (page) => {
    await ask(page)
    await ready(page)
    const at = await middle(page, button('Allow once'))
    const id = (await vault(page)).approvals[0].id
    await page.act(fixture('fixture.act', { do: 'approval_end', id }))
    // Past the line that says it ended, so that the next card stands where this one stood.
    await page.waitFor(`!(${SHOWN})`, { ms: 8000, what: 'the card and its line gone' })
    await page.act({ hover: at })
    await ask(page)
    await page.waitFor(SHOWN)
    assert.equal(await under(page, at, button('Allow once')), true, 'the button is under the pointer')
    await page.act({ click: at })
    await page.act({ wait: 200 })
    assert.deepEqual(await answers(page), [])
    await page.act({ wait: SETTLED })
    await page.act({ click: at })
    await page.waitFor(`!(${SHOWN})`)
    assert.equal((await answers(page)).length, 1)
  })

  check(`approvals, ${name}: Take Control of its computer ends the question`, { page: page_, scenario: 'approval-login' }, async (page) => {
    await ready(page)
    await control(page)
    const line = `document.querySelector('.pk-approval-ended')`
    const why = 'You took control, so that question has ended.'
    await page.waitFor(`${line}.getClientRects().length > 0 && ${line}.textContent === ${JSON.stringify(why)}`, { what: 'why it ended' })
    assert.equal(await page.evaluate(`[...${CARD}.querySelectorAll('button')].some((b) => b.getClientRects().length)`), false)
  })

  check(`approvals, ${name}: the picture keeps its size when a card comes`, { page: page_, scenario: 'vault-some' }, async (page) => {
    const size = () =>
      page.evaluate(`(() => { const b = document.querySelector('.pk-canvas').getBoundingClientRect(); return [b.width, b.height${page_ === 'tab' ? ', b.x, b.y' : ''}] })()`)
    await page.waitFor(`document.querySelector('.pk-canvas')?.getClientRects().length > 0`)
    await page.act({ wait: 500 })
    const before = await size()
    await ask(page, { spaceId: page_ === 'tab' ? 'app' : 'docs' })
    await ready(page)
    assert.deepEqual(await size(), before)
  })
}

check('approvals, tab: typing into a controlled picture goes on while a card comes', { page: 'tab', scenario: 'vault-some' }, async (page) => {
  await control(page)
  await page.act({ type: 'ab' })
  await ask(page, { spaceId: 'docs' })
  await ready(page)
  await page.act({ type: 'cd' })
  await page.act({ wait: 300 })
  const keys = (await went(page)).filter((e) => /^Key[A-D]\+$/.test(e))
  assert.deepEqual(keys, ['KeyA+', 'KeyB+', 'KeyC+', 'KeyD+'])
  assert.equal(await page.evaluate(`document.activeElement.classList.contains('pk-canvas')`), true)
  assert.deepEqual(await answers(page), [])
})

check('approvals, sidebar: a form half filled in stays, with the focus in it', { scenario: 'vault-some' }, async (page) => {
  const typed = `document.querySelector('#pk-cred-name').value === 'made-up half'`
  await page.act({ click: '.pk-credentials-open' })
  await page.waitFor(`document.querySelector('.pk-credential-name') !== null`)
  await page.act({ click: '.pk-credentials-list > .pk-actions button:first-child' })
  await page.act({ type: 'made-up half' })
  await ask(page)
  await ready(page)
  assert.equal(await page.evaluate(`${typed} && document.activeElement.id === 'pk-cred-name'`), true)
  // Scrolled into view, it is a new button for a second.
  await middle(page, button('Deny'))
  await page.act({ wait: SETTLED })
  await click(page, 'Deny')
  await page.waitFor(`!(${SHOWN})`)
  assert.equal(await page.evaluate(typed), true)
})

check('approvals, sidebar: a long command is read and allowed by keyboard', { scenario: 'approval-long-command' }, async (page) => {
  const box = `document.querySelector('.pk-approval-target')`
  await ready(page)
  assert.equal((await cardText(page)).includes('made-up-end-of-command'), true, 'the end is on show')
  assert.deepEqual([await off(page, 'Allow once'), await off(page, 'Allow for this session'), await off(page, 'Deny')], [true, true, false])
  await tabTo(page, button('Show all'))
  await page.act({ key: 'Enter' })
  await page.waitFor(`${box}.textContent.length === 8192`, { what: 'the whole command' })
  await tabTo(page, box)
  assert.equal(await page.evaluate(`${box}.scrollHeight > ${box}.clientHeight`), true)
  await page.act({ key: 'End' })
  await page.waitFor(`${box}.scrollTop > 0`, { what: 'the box to scroll' })
  await page.act({ wait: SETTLED })
  await tabTo(page, button('Allow once'))
  await page.act({ key: 'Enter' })
  await page.waitFor(`!(${SHOWN})`)
  assert.deepEqual(await answers(page), [['made-up-approval-1', 'once', true]])
})

check('approvals, sidebar: another computer has a button that shows it and leaves the card', { scenario: 'approval-other-computer' }, async (page) => {
  await ready(page)
  await click(page, 'Show Research bot')
  await page.waitFor(`[...document.querySelectorAll('.pk-heading')].some((n) => n.getClientRects().length && n.textContent === 'Research bot')`)
  assert.equal(await page.evaluate(`Boolean(${button('Show Research bot')})`), false)
  assert.equal(await page.evaluate(SHOWN), true)
  assert.deepEqual(await answers(page), [])
})

for (const [name, page_] of PAGES) {
  check(`approvals, ${name}: markup is shown as text`, { page: page_, scenario: 'approval-markup' }, async (page) => {
    await ready(page)
    assert.equal(await page.evaluate(`${CARD}.querySelectorAll('img, script, b, i, u').length`), 0)
    const text = await cardText(page)
    for (const part of ['<img src=x onerror=alert(1)>', '<u>app</u>. Press Allow once', '<b>Local settings</b>', 'press <b>Allow once</b>']) {
      assert.equal(text.includes(part), true, part)
    }
  })
}

for (const theme of ['light', 'dark']) {
  for (const scenario of ['approval-long-command', 'approval-markup', 'approval-three']) {
    check(`approvals, 240 px, ${theme}: nothing sticks out, ${scenario}`, { scenario, theme, width: 240 }, async (page) => {
      await ready(page)
      await noSideways(page, 'shortened')
      if (scenario !== 'approval-long-command') return
      await click(page, 'Show all')
      await page.waitFor(`document.querySelector('.pk-approval-target').textContent.length === 8192`)
      await noSideways(page, 'whole')
    })
  }
}
