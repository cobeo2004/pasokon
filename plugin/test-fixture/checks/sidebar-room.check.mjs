// No room: what each way out sends, and a paused computer taken with no room to start it.

import assert from 'node:assert/strict'
import { setTimeout as sleep } from 'node:timers/promises'
import { textOf, shown, reads, focusIsCanvas, scenario } from './harness.mjs'
import { active, asked, both, button, click, isOff, onShow, refuse } from './sidebar-steps.mjs'

const HEADING = '.pk-room .pk-part-heading'
const row = (id) => `.pk-room-row[data-id="${id}"]`
const names = (page) => onShow(page, '.pk-room-name')
const MEMORY = 'Not enough memory to start another computer.'
const LIMIT = '3 computers are already running.'
const start = (spaceId) => ['space.run', { spaceId, op: 'start' }]
const stop = ['space.run', { spaceId: 'docs', op: 'stop' }]

/** Presses Start over the picture of `app`, which is off while every place is taken. */
async function refusedStart(page, code) {
  await reads(page, '.pk-heading', 'app')
  if (code) await page.act(refuse(code, MEMORY))
  await click(page, '.pk-overlay', 'Start')
  await reads(page, HEADING, code ? MEMORY : LIMIT)
  await page.clearCalls()
}

both('limit: the list takes the focus, Suspend frees a place, and Start app starts it', { scenario: 'limit-reached' }, async (page) => {
  await refusedStart(page)
  assert.equal(await active(page), LIMIT)
  assert.deepEqual(await names(page), ['docs', 'extra', 'Research bot'])
  assert.equal(await isOff(page, '.pk-room', 'Start app'), true)
  assert.equal(await shown(page, '.pk-overlay .pk-error'), false, 'the refusal is not said twice')

  await click(page, row('docs'), 'Suspend')
  await page.waitFor(`![...document.querySelectorAll('.pk-room-name')].some((n) => n.textContent === 'docs')`)
  assert.deepEqual(await asked(page), [['space.run', { spaceId: 'docs', op: 'suspend' }]])

  await page.clearCalls()
  await click(page, '.pk-room', 'Start app')
  await reads(page, '.pk-meta', 'Docker · Running')
  await page.waitFor(`document.querySelector('.pk-room').hidden`)
  assert.deepEqual(await asked(page), [start('app')])
})

both('memory: Stop… asks, nothing goes on Cancel or Escape, and Stop then Start app starts it', { scenario: 'limit-reached' }, async (page) => {
  await refusedStart(page, 'not_enough_memory')
  const question = `.pk-room ${row('docs')} .pk-confirm p`
  for (const leave of ['Cancel', { key: 'Escape' }]) {
    await click(page, row('docs'), 'Stop…')
    assert.match(await textOf(page, question), /^Stop docs\? /)
    assert.equal(await active(page), 'Cancel')
    if (leave === 'Cancel') await click(page, row('docs'), 'Cancel')
    else await page.act(leave)
    assert.equal(await active(page), 'Stop…', 'focus goes back to what asked')
  }
  await sleep(200)
  assert.deepEqual(await asked(page), [])

  await click(page, row('docs'), 'Stop…')
  await click(page, `${row('docs')} .pk-confirm`, 'Stop')
  await page.waitFor(`![...document.querySelectorAll('.pk-room-name')].some((n) => n.textContent === 'docs')`)
  assert.deepEqual(await asked(page), [stop])

  await page.clearCalls()
  await click(page, '.pk-room', 'Start app')
  await reads(page, '.pk-meta', 'Docker · Running')
  await page.waitFor(`document.querySelector('.pk-room').hidden`)
  assert.deepEqual(await asked(page), [start('app')])
})

both('Close sends nothing and gives the focus back', { scenario: 'limit-reached' }, async (page) => {
  await refusedStart(page)
  await click(page, '.pk-room', 'Close')
  await sleep(200)
  assert.equal(await shown(page, '.pk-room'), false)
  assert.equal(await active(page), 'Start')
  assert.deepEqual(await asked(page), [])
})

both('a press on Suspend that its row changes under pauses nothing', { scenario: 'limit-reached' }, async (page) => {
  await refusedStart(page)
  const found = await button(page, row('docs'), 'Suspend')
  const at = await page.evaluate(`(() => { const n = document.querySelector('${found}'); n.scrollIntoView({ block: 'center' })
    const box = n.getBoundingClientRect(); return [box.x + box.width / 2, box.y + box.height / 2] })()`)
  await page.evaluate(`window.clicks = 0; document.querySelector('${found}').addEventListener('click', () => window.clicks++)`)
  await page.act({ mousedown: at })
  // The person takes docs from somewhere else, so the row now says so.
  await page.act({ fixture: { name: 'lease.take', input: { spaceId: 'docs' } } })
  await reads(page, `${row('docs')} .pk-room-who`, "You're in control")
  await page.clearCalls()
  await page.act({ mouseup: at })
  assert.equal(await page.evaluate('window.clicks'), 1, 'the click reached the same button')
  await sleep(300)
  assert.deepEqual(await asked(page), [])
})

both('Start one refused opens No room, and its repeat asks for the same computer', { scenario: 'empty' }, async (page) => {
  await page.waitFor(`document.querySelector('.pk-start-one').getClientRects().length > 0`)
  await page.act(refuse('space_limit_reached'))
  await click(page, '.pk-start-one', 'Start one')
  await reads(page, HEADING, LIMIT)
  await page.clearCalls()
  await click(page, '.pk-room', 'Start app')
  await reads(page, '.pk-heading', 'app')
  await page.waitFor(`document.querySelector('.pk-room').hidden`)
  assert.deepEqual(await asked(page), [['space.create', { name: 'app', workspaceId: 'ws-app', source: { kind: 'docker' } }]])
})

both('a refused form stays, and No room says to press Create again', { scenario: 'status-running' }, async (page) => {
  await click(page, '.pk-new', 'New computer')
  await page.act({ type: 'Extra' })
  await page.act(refuse('not_enough_memory', MEMORY))
  await click(page, '.pk-form', 'Create')
  await reads(page, HEADING, MEMORY)
  assert.equal(await textOf(page, '.pk-room-note'), 'Then press Create again.')
  assert.deepEqual(await onShow(page, '.pk-room button'), ['Stop…', 'Close'])
  assert.equal(await shown(page, '.pk-form'), true)
  await click(page, '.pk-form', 'Create')
  await reads(page, '.pk-heading', 'Extra')
  await page.waitFor(`document.querySelector('.pk-room').hidden`)
})

const choose = async (page, label) => {
  await page.act({ click: '.pk-menu > button' })
  await page.evaluate(`[...document.querySelectorAll('.pk-menu-item')].find((n) => n.firstElementChild.textContent === ${JSON.stringify(label)}).click()`)
}
const ran = (op) => ['space.run', { spaceId: 'app', op }]
const CODES = [
  ['space_limit_reached', LIMIT],
  ['not_enough_memory', MEMORY]
]

for (const [code, heading] of CODES) {
  both(`${code}: Restart over the picture opens No room, and Restart app sends it once`, { scenario: 'failed-space' }, async (page) => {
    await reads(page, '.pk-meta', 'Docker · Failed')
    await page.act(refuse(code, MEMORY))
    await click(page, '.pk-overlay', 'Restart')
    await reads(page, HEADING, heading)
    assert.equal(await shown(page, '.pk-overlay .pk-error'), false)
    await page.clearCalls()
    await click(page, '.pk-room', 'Restart app')
    await reads(page, '.pk-meta', 'Docker · Running')
    await page.waitFor(`document.querySelector('.pk-room').hidden`)
    assert.deepEqual(await asked(page), [ran('restart')])
  })

  both(`${code}: Restart in More on a running computer opens No room, which stays`, {}, async (page) => {
    await reads(page, '.pk-meta', 'Docker · Running')
    await page.act(refuse(code, MEMORY))
    await choose(page, 'Restart')
    await reads(page, HEADING, heading)
    await page.act(scenario('agent-working'))
    await sleep(300)
    assert.equal(await shown(page, '.pk-room'), true)
    await page.clearCalls()
    await click(page, '.pk-room', 'Restart app')
    await page.waitFor(`document.querySelector('.pk-room').hidden`)
    assert.deepEqual(await asked(page), [ran('restart')])
  })

  both(`${code}: Reset in More opens No room, and Reset app… asks before it is sent again`, {}, async (page) => {
    await reads(page, '.pk-meta', 'Docker · Running')
    await page.act(refuse(code, MEMORY))
    await choose(page, 'Reset…')
    await click(page, '.pk-shown .pk-actions-box', 'Reset')
    await reads(page, HEADING, heading)
    await leftUnanswered(page)
    await click(page, '.pk-room', 'Reset app…')
    await click(page, '.pk-room .pk-confirm', 'Reset')
    await page.waitFor(`document.querySelector('.pk-room').hidden`)
    assert.deepEqual(await asked(page), [ran('reset')])
  })
}

/** Leaves the question about Reset both ways, and checks that nothing went. */
async function leftUnanswered(page) {
  await page.clearCalls()
  for (const leave of ['Cancel', { key: 'Escape' }]) {
    await click(page, '.pk-room', 'Reset app…')
    assert.equal(await textOf(page, '.pk-room .pk-confirm p'), 'Reset app? Everything on it is erased and it starts fresh.')
    assert.equal(await active(page), 'Cancel')
    if (leave === 'Cancel') await click(page, '.pk-room .pk-confirm', 'Cancel')
    else await page.act(leave)
    assert.equal(await active(page), 'Reset app…')
  }
  await sleep(200)
  assert.deepEqual(await asked(page), [])
}

const resume = ['space.run', { spaceId: 'app', op: 'resume' }]
const take = ['lease.take', { spaceId: 'app' }]
/** Takes the paused `app`, with the fixture refusing to start it. */
async function taken(page, code) {
  await reads(page, '.pk-meta', 'Docker · Paused')
  if (code) await page.act(refuse(code, MEMORY))
  await page.clearCalls()
  await page.act({ click: '.pk-take' })
  await page.waitFor(`document.querySelector('.pk-strip-text').textContent.startsWith("You're in control")`, { what: 'control' })
}

both('taking a paused computer with every place taken gives control and lists what could make room', { scenario: 'paused-while-full' }, async (page) => {
  await taken(page)
  await reads(page, HEADING, LIMIT)
  await reads(page, '.pk-strip-text', "You're in control. Claude asked: Sign in to the staging site, then hand back.")
  assert.equal(await shown(page, '.pk-lease .pk-error'), false, 'the list says it, so the strip does not')
  await reads(page, '.pk-news', LIMIT)
  assert.equal(await focusIsCanvas(page), true, 'the focus stays where Take Control put it')
  assert.deepEqual(await asked(page), [take])

  await click(page, row('bot'), 'Suspend')
  await page.waitFor(`document.querySelector('${row('bot')}') === null`)
  await page.clearCalls()
  await click(page, '.pk-room', 'Resume app')
  await reads(page, '.pk-meta', 'Docker · Running')
  await page.waitFor(`document.querySelector('.pk-room').hidden`)
  assert.deepEqual(await asked(page), [resume])
})

both('taking a paused computer with no memory for it lists what could be stopped', { scenario: 'paused-while-full' }, async (page) => {
  await taken(page, 'not_enough_memory')
  await reads(page, HEADING, MEMORY)
  assert.deepEqual(await onShow(page, '.pk-room button'), ['Stop…', 'Stop…', 'Stop…', 'Resume app', 'Close'])
  assert.equal(await shown(page, '.pk-lease .pk-error'), false)
})

both('another refusal to start shows in the strip, and Hand Back still works', { scenario: 'paused-while-full' }, async (page) => {
  await taken(page, 'backend_failed')
  await reads(page, '.pk-lease > .pk-error', MEMORY)
  assert.equal(await shown(page, '.pk-room'), false)
  await click(page, '.pk-lease', 'Hand Back')
  await page.waitFor(`document.querySelector('.pk-lease > .pk-error').hidden`)
})

both('a Snapshot leaves the list, its question and the focus alone', { scenario: 'limit-reached' }, async (page) => {
  await refusedStart(page)
  await page.act(refuse('not_enough_memory', MEMORY))
  await click(page, '.pk-room', 'Close')
  await click(page, '.pk-overlay', 'Start')
  await reads(page, HEADING, MEMORY)
  await click(page, row('docs'), 'Stop…')
  await page.act(scenario('limit-reached'))
  await sleep(400)
  assert.equal(await active(page), 'Cancel')
  assert.equal(await shown(page, `${row('docs')} .pk-confirm`), true)
})
