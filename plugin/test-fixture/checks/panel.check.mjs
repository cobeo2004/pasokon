// The sidebar panel: which Space it shows, its list, and what a new Snapshot must not disturb.

import assert from 'node:assert/strict'
import { setTimeout as sleep } from 'node:timers/promises'
import { check, LIVE, textOf, shown, reads, focused, count } from './harness.mjs'

const scenario = (name) => ({ fixture: { name: 'fixture.set', input: { name } } })
const row = (name) => `.pk-computer[data-id="${name}"]`
const current = (page) =>
  page.evaluate(`[...document.querySelectorAll('.pk-computer[aria-current="true"]')].map((n) => n.dataset.id)`)
const openMenu = { click: '.pk-menu > button' }
check('Show brings the Space that needs you, and nothing switches by itself', { scenario: 'another-asks' }, async (page) => {
  await page.waitFor(LIVE)
  assert.equal(await textOf(page, '.pk-needs-text'), 'docs needs you')
  await sleep(2500) // past a heartbeat
  assert.equal(await textOf(page, '.pk-heading'), 'app')
  await page.act({ click: '.pk-needs button' })
  await reads(page, '.pk-heading', 'docs')
  await reads(page, '.pk-strip-text', 'Claude needs you')
  assert.equal(await shown(page, '.pk-needs'), false)
  assert.equal(await page.evaluate(`document.activeElement.classList.contains('pk-heading')`), true, 'focus goes to what was asked for')
  const opened = (await page.calls()).filter((call) => call.name === 'viewer.open').at(-1).input
  assert.deepEqual([opened.spaceId, opened.takeOver], ['docs', true])
})

check('the row is read out politely when it appears or changes Space, each time as new text', { scenario: 'agent-working' }, async (page) => {
  await page.waitFor(LIVE)
  // Kept from before there is anything to say: a live region that arrives with its text is not read.
  await page.evaluate(`(() => {
    window.region = [...document.querySelectorAll('.pk-panel > [aria-live="polite"]')].at(-1)
    window.heard = []
    new MutationObserver((records) => records.forEach((r) => r.addedNodes.forEach((n) => window.heard.push(n.textContent))))
      .observe(window.region, { childList: true })
  })()`)
  const heard = () => page.evaluate('window.heard')
  const hears = (count) => page.waitFor(`window.heard.length === ${count}`, { ms: 8000, what: `${count} announcements` })
  for (const [name, count] of [['another-asks', 1], ['another-asks', 1], ['agent-working', 1], ['another-asks', 2]]) {
    await page.act(scenario(name))
    await hears(count)
    await sleep(250)
  }
  assert.deepEqual(await heard(), ['docs needs you', 'docs needs you'])
  await page.act(scenario('two-ask'))
  await sleep(300)
  await page.act({ click: '.pk-needs button' })
  await hears(3)
  assert.equal((await heard()).at(-1), 'Research bot needs you')
})

for (const [name, asked, said] of [
  ['the shown computer', 'agent-asks', /^Claude needs you\. Sign in/],
  ['another computer', 'another-asks', /^docs needs you$/]
]) {
  check(`a request already waiting on ${name} is read out: its region is on show before the words`, { scenario: asked, hold: ['state.get'] }, async (page) => {
    // Every live region there is before the first Snapshot, and whether a screen reader can see it.
    await page.evaluate(`(() => {
      window.heard = []
      for (const region of document.querySelectorAll('[aria-live]')) {
        if (region.closest('[hidden]')) continue
        new MutationObserver(() => region.textContent && window.heard.push(region.textContent))
          .observe(region, { childList: true, characterData: true, subtree: true })
      }
    })()`)
    await page.act({ release: 'state.get' })
    await page.waitFor(`document.querySelector('.pk-computer') !== null`)
    await sleep(200)
    const heard = await page.evaluate('window.heard')
    assert.ok(heard.some((text) => said.test(text)), JSON.stringify(heard))
  })
}

check('with two asking, the row names the one that asked first, then the next', { scenario: 'two-ask' }, async (page) => {
  await page.waitFor(LIVE)
  assert.equal(await textOf(page, '.pk-needs-text'), 'docs needs you')
  await page.act({ click: '.pk-needs button' })
  await reads(page, '.pk-needs-text', 'Research bot needs you')
  assert.equal(await focused(page), 'Show', 'the button keeps the focus while there is another')
})

check('a press on a row shows that Space and marks it', { scenario: 'agent-working' }, async (page) => {
  await page.waitFor(LIVE)
  assert.deepEqual(await current(page), ['app'])
  await page.act({ click: row('bot') })
  await reads(page, '.pk-heading', 'Research bot')
  assert.deepEqual(await current(page), ['bot'])
  assert.equal(await page.evaluate(`document.activeElement.dataset.id`), 'bot')
})

check('Snapshots that change nothing rebuild nothing, and focus stays on a row', { scenario: 'agent-working' }, async (page) => {
  await page.waitFor(LIVE)
  await page.evaluate(`document.querySelector('${row('docs')}').focus()`)
  await page.evaluate(`(() => {
    window.mark = document.activeElement
    window.moved = 0
    new MutationObserver((records) => (window.moved += records.filter((r) => r.type === 'childList').length))
      .observe(document.querySelector('.pk-panel'), { subtree: true, childList: true })
  })()`)
  for (let i = 0; i < 3; i++) {
    await page.act(scenario('agent-working'))
    await sleep(250)
  }
  assert.equal(await page.evaluate(`document.activeElement === window.mark`), true)
  assert.equal(await page.evaluate('window.moved'), 0, 'nodes added or removed')
})

check('a row that moves to another group keeps the focus', { scenario: 'agent-working' }, async (page) => {
  await page.waitFor(LIVE)
  await page.evaluate(`document.querySelector('${row('docs')}').focus()`)
  // Focus moves to the docs workspace, so docs goes to the top group.
  await page.act(scenario('control-while-docs-asks'))
  await page.waitFor(`document.querySelector('.pk-group h3').textContent === 'This workspace'
    && document.querySelector('.pk-group .pk-computer').dataset.id === 'docs'`)
  assert.equal(await page.evaluate(`document.activeElement.dataset.id`), 'docs')
})

check('the open menu survives a Snapshot', { scenario: 'agent-working' }, async (page) => {
  await page.waitFor(LIVE)
  await page.act(openMenu)
  await page.act({ key: 'ArrowDown' })
  const before = await focused(page)
  await page.act(scenario('agent-working'))
  await sleep(300)
  assert.equal(await shown(page, '.pk-menu-list'), true)
  assert.equal(await focused(page), before)
})

check('while the person has control, a request elsewhere and a changed focus switch nothing', { scenario: 'human-in-control' }, async (page) => {
  await page.waitFor(LIVE)
  await reads(page, '.pk-heading', 'app')
  await page.act(scenario('control-while-docs-asks'))
  await reads(page, '.pk-needs-text', 'docs needs you')
  await sleep(300)
  assert.equal(await textOf(page, '.pk-heading'), 'app')
  assert.deepEqual(await current(page), ['app'])
})

const TITLE = '.pk-setup .pk-part-heading'

for (const [name, title] of [['not-ready', "pasokon isn't ready yet"], ['checking', 'Checking…']]) {
  check(`while health is "${title}" the shown Space is hidden and the list stays`, { scenario: name }, async (page) => {
    await reads(page, TITLE, title)
    assert.equal(await shown(page, '.pk-shown'), false)
    assert.equal(await shown(page, row('docs')), true)
  })
}

check('setup lists every check, and the Space comes back when health does', { scenario: 'not-ready' }, async (page) => {
  await reads(page, TITLE, "pasokon isn't ready yet")
  const titles = await page.evaluate(`[...document.querySelectorAll('.pk-check-title')].map((n) => n.textContent)`)
  assert.deepEqual(titles, ['Orca', 'pasokon sidecar', 'Docker', 'Desktop image', 'Lume'])
  await page.act(scenario('agent-working'))
  await page.waitFor(LIVE, { ms: 10_000 })
  assert.equal(await shown(page, '.pk-shown'), true)
  assert.equal(await shown(page, '.pk-empty'), false)
  assert.equal(await shown(page, '.pk-setup'), false)
})

check('not ready while the person has control: the name and the strip stay, to hand back', { scenario: 'not-ready-in-control' }, async (page) => {
  await reads(page, TITLE, "pasokon isn't ready yet")
  await reads(page, '.pk-heading', 'app')
  for (const gone of ['.pk-screen', '.pk-open-tab', '.pk-menu', '.pk-meta']) assert.equal(await shown(page, gone), false, gone)
  const tops = await page.evaluate(`['.pk-heading', '.pk-strip', '${TITLE}'].map((s) => document.querySelector(s).getBoundingClientRect().top)`)
  assert.deepEqual(tops, [...tops].sort((a, b) => a - b))
  await page.act({ click: '.pk-hand-back' })
  await page.act({ click: '.pk-send' })
  // It is the agent's again, so there is nothing left to hand.
  await page.waitFor(`document.querySelector('.pk-shown').hidden`)
  assert.equal(count(await page.calls(), 'lease.handBack'), 1)
})

for (const [name, text, offered] of [
  ['empty', 'app has no computer yet.', ['Start one']],
  ['not-local', 'Computers work only with workspaces on this Mac.', []],
  ['no-workspace', 'Open a workspace, or make a standalone computer.', []]
]) {
  check(`with no computer chosen, "${name}" says why, offering ${offered[0] ?? 'nothing'}`, { scenario: name }, async (page) => {
    await reads(page, '.pk-empty-text', text)
    assert.equal(await shown(page, '.pk-shown'), false)
    const buttons = `[...document.querySelectorAll('.pk-empty button')].filter((n) => n.getClientRects().length).map((n) => n.textContent)`
    assert.deepEqual(await page.evaluate(buttons), offered)
  })
}

check('markup in the names of computers shows as text', { scenario: 'markup-in-names' }, async (page) => {
  await page.waitFor(LIVE)
  assert.equal(await textOf(page, '.pk-heading'), '<i>app</i>')
  assert.equal(await textOf(page, '.pk-needs-text'), '<b>docs</b> needs you')
  assert.equal(await textOf(page, `${row('app')} .pk-computer-name`), '<i>app</i>')
  assert.equal(await page.evaluate(`document.querySelectorAll('i, b, u, img').length`), 0)
})

check('markup in a check or a workspace name shows as text', { scenario: 'markup-in-checks' }, async (page) => {
  await reads(page, '.pk-check-title', '<b>Docker</b>')
  assert.equal(await textOf(page, '.pk-check-detail'), '<img src=x>')
  await page.act(scenario('markup-in-workspace'))
  await reads(page, '.pk-empty-text', '<u>ws</u> has no computer yet.')
  assert.equal(await page.evaluate(`document.querySelectorAll('i, b, u, img').length`), 0)
})

check('everything is reached by Tab, in the order it is seen', { scenario: 'another-asks' }, async (page) => {
  await page.waitFor(LIVE)
  const seen = []
  for (let i = 0; i < 7; i++) {
    await page.act({ key: 'Tab' })
    seen.push(
      await page.evaluate(`(() => { const n = document.activeElement
        return n.classList.contains('pk-canvas') ? 'canvas' : (n.dataset.id ?? n.textContent) })()`)
    )
  }
  assert.deepEqual(seen, ['Show', 'Take Control', 'canvas', 'Open Full Tab', 'More', 'app', 'docs'])
  assert.equal(await page.evaluate(`getComputedStyle(document.activeElement).outlineStyle`), 'solid', 'the focus can be seen')
  await page.act({ key: 'Enter' })
  await reads(page, '.pk-heading', 'docs')
})
