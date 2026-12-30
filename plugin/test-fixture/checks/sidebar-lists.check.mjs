// Left over, the removed-workspace question and logs: what each button sends, and what a question
// left unanswered does not.

import assert from 'node:assert/strict'
import { setTimeout as sleep } from 'node:timers/promises'
import { LIVE, textOf, shown, reads, until } from './harness.mjs'
import { act, active, asked, both, button, click, isOff, scenario } from './sidebar-steps.mjs'

const orphan = (n) => `.pk-orphan:nth-child(${n})`
const orphanRun = (op, runtimeId = 'r1') => ['orphan.run', { runtimeId, op }]

/** Opens the question of `label` in `scope`, leaves it both ways, and checks that nothing went. */
async function leftAlone(page, scope, label, question) {
  await page.clearCalls()
  for (const leave of ['Cancel', { key: 'Escape' }]) {
    await click(page, scope, label)
    assert.equal(await textOf(page, `${scope} .pk-confirm p`), question)
    assert.equal(await active(page), 'Cancel')
    if (leave === 'Cancel') await click(page, `${scope} .pk-confirm`, 'Cancel')
    else await page.act(leave)
    assert.equal(await shown(page, `${scope} .pk-confirm`), false)
    assert.equal(await active(page), label)
  }
  await sleep(200)
  assert.deepEqual(await asked(page), [])
}

both('left over: Re-attach sends one request and shows the computer', { scenario: 'orphans' }, async (page) => {
  await page.waitFor(LIVE)
  await page.clearCalls()
  await click(page, orphan(1), 'Re-attach')
  await reads(page, '.pk-heading', 'pasokon-old')
  await sleep(200)
  assert.deepEqual(await asked(page), [orphanRun('reattach')])
})

both('left over: Stop and Delete… ask first, and send one request on yes', { scenario: 'orphans' }, async (page) => {
  await page.waitFor(LIVE)
  await leftAlone(page, orphan(1), 'Stop', 'Stop pasokon-old? Its files are kept, but open apps close and unsaved work is lost.')
  await leftAlone(page, orphan(1), 'Delete…', 'Delete this leftover computer? Its files are gone for good.')

  await click(page, orphan(1), 'Stop')
  await click(page, `${orphan(1)} .pk-confirm`, 'Stop')
  await page.waitFor(`document.querySelector('.pk-orphan-facts').textContent.startsWith('Off')`)
  assert.deepEqual(await asked(page), [orphanRun('stop')])

  await page.clearCalls()
  await click(page, orphan(1), 'Delete…')
  await click(page, `${orphan(1)} .pk-confirm`, 'Delete')
  await page.waitFor(`document.querySelectorAll('.pk-orphan').length === 1`)
  assert.deepEqual(await asked(page), [orphanRun('delete')])
})

both('left over: a press on Re-attach that its row changes under does nothing', { scenario: 'orphans' }, async (page) => {
  await page.waitFor(LIVE)
  const found = await button(page, orphan(1), 'Re-attach')
  const at = await page.evaluate(`(() => { const n = document.querySelector('${found}'); n.scrollIntoView({ block: 'center' })
    const box = n.getBoundingClientRect(); return [box.x + box.width / 2, box.y + box.height / 2] })()`)
  await page.evaluate(`window.clicks = 0; document.querySelector('${found}').addEventListener('click', () => window.clicks++)`)
  await page.act({ mousedown: at })
  await page.act({ fixture: { name: 'orphan.run', input: { runtimeId: 'r1', op: 'stop' } } })
  await page.waitFor(`document.querySelector('.pk-orphan-facts').textContent.startsWith('Off')`, { ms: 8000, what: 'the row to read Off' })
  await page.clearCalls()
  await page.act({ mouseup: at })
  assert.equal(await page.evaluate('window.clicks'), 1, 'the click reached the same button')
  await sleep(300)
  assert.deepEqual(await asked(page), [])
})

both('left over: markup in a label stays text', { scenario: 'markup-orphans' }, async (page) => {
  await page.waitFor(`document.querySelector('.pk-orphan') !== null`)
  assert.equal(await textOf(page, '.pk-orphan-label'), '<img src=x onerror="window.injected=true">')
  assert.deepEqual(
    await page.evaluate(`[document.querySelectorAll('.pk-left img, .pk-left b').length, Boolean(window.injected)]`),
    [0, false]
  )
})

const GONE = '.pk-removed'

both('removed workspace: Keep sends one request, and the question goes', { scenario: 'removed-workspace' }, async (page) => {
  await page.waitFor(LIVE)
  await page.clearCalls()
  await click(page, GONE, 'Keep')
  await page.waitFor(`document.querySelector('${GONE}') === null`)
  assert.deepEqual(await asked(page), [['space.run', { spaceId: 'gone-ws', op: 'keep' }]])
})

both('removed workspace: Delete… asks first, and sends one request on yes', { scenario: 'removed-workspace' }, async (page) => {
  await page.waitFor(LIVE)
  assert.equal(await textOf(page, '.pk-removed-text'), 'old-feature was removed. Keep its computer?')
  assert.equal(await page.evaluate(`document.querySelector('.pk-computer ${GONE}') === null`), true, 'not inside the row’s button')
  await leftAlone(page, GONE, 'Delete…', 'Delete old-feature? Its files are gone for good.')
  await click(page, GONE, 'Delete…')
  await click(page, `${GONE} .pk-confirm`, 'Delete')
  await page.waitFor(`document.querySelector('.pk-computer[data-id="gone-ws"]') === null`)
  assert.deepEqual(await asked(page), [['space.run', { spaceId: 'gone-ws', op: 'delete' }]])
})

both('removed workspace: the row still shows the computer, and a Snapshot keeps the question', { scenario: 'removed-workspace' }, async (page) => {
  await page.waitFor(LIVE)
  await click(page, GONE, 'Delete…')
  await page.act(scenario('removed-workspace'))
  await sleep(300)
  assert.equal(await active(page), 'Cancel')
  await page.act({ click: '.pk-computer[data-id="gone-ws"]' })
  await reads(page, '.pk-heading', 'old-feature')
})

const openLogs = async (page) => {
  await page.act({ click: '.pk-menu > button' })
  await page.evaluate(`[...document.querySelectorAll('.pk-menu-item')].find((n) => n.firstElementChild.textContent === 'Logs').click()`)
  await page.waitFor(`document.querySelector('.pk-logs-box').textContent !== ''`, { what: 'the lines' })
}
const logs = ['space.logs', { spaceId: 'app' }]

both('logs: More opens them once, in the computers’ place, and Refresh asks once more', {}, async (page) => {
  await page.waitFor(LIVE)
  await page.clearCalls()
  await openLogs(page)
  assert.equal(await textOf(page, '.pk-logs .pk-part-heading'), 'Logs for app')
  assert.equal(await textOf(page, '.pk-logs-box'), 'desktop started\nviewer attached')
  assert.equal(await shown(page, '.pk-computers'), false)
  assert.deepEqual(await asked(page), [logs])

  await page.act(act({ do: 'logs', lines: ['one more'], truncated: true }))
  await page.clearCalls()
  await click(page, '.pk-logs', 'Refresh')
  await reads(page, '.pk-logs-box', 'one more')
  assert.equal(await textOf(page, '.pk-logs-note'), 'Only the last lines are shown.')
  assert.deepEqual(await asked(page), [logs])
})

both('logs: Save… offers the lines under the computer’s name, once', {}, async (page) => {
  await page.waitFor(LIVE)
  await openLogs(page)
  await page.clearCalls()
  await click(page, '.pk-logs', 'Save…')
  await page.waitFor(`document.querySelector('.pk-logs').textContent.includes('Saved')`)
  assert.deepEqual(page.orcaCalls.filter((call) => call.note === 'saveAs').map((call) => call.detail), [
    { suggestedName: 'app-logs.txt', mimeType: 'text/plain', data: 'desktop started\nviewer attached\n' }
  ])
  assert.deepEqual(await asked(page), [])
})

both('logs: Close sends nothing, drops the lines and gives the focus back', {}, async (page) => {
  await page.waitFor(LIVE)
  await openLogs(page)
  await page.clearCalls()
  await click(page, '.pk-logs', 'Close')
  assert.equal(await shown(page, '.pk-computers'), true)
  assert.equal(await active(page), 'More')
  assert.equal(await page.evaluate(`document.body.textContent.includes('viewer attached')`), false)
  assert.deepEqual(await asked(page), [])
})

both('logs: the failed picture opens them, markup stays text, and no lines says so', { scenario: 'status-failed' }, async (page) => {
  await page.act(act({ do: 'logs', lines: ['<img src=x onerror="window.injected=true">'] }))
  await page.clearCalls()
  await click(page, '.pk-overlay', 'Logs')
  await page.waitFor(`document.querySelector('.pk-logs-box').textContent !== ''`)
  assert.deepEqual(await page.evaluate(`[document.querySelectorAll('.pk-logs img').length, Boolean(window.injected)]`), [0, false])
  assert.deepEqual(await asked(page), [logs])
  await page.act(act({ do: 'logs', lines: [] }))
  await click(page, '.pk-logs', 'Refresh')
  await page.waitFor(`document.querySelector('.pk-logs').textContent.includes('No logs yet.')`)
  assert.equal(await isOff(page, '.pk-logs', 'Save…'), true)
})

both('logs: a Snapshot keeps the focus on the box and the place in it', {}, async (page) => {
  await page.waitFor(LIVE)
  await page.act(act({ do: 'logs', lines: Array.from({ length: 80 }, (_, i) => `line ${i} ${'x'.repeat(120)}`) }))
  await openLogs(page)
  await page.evaluate(`const box = document.querySelector('.pk-logs-box'); box.focus(); box.scrollTop = 100; box.scrollLeft = 60`)
  await page.act(scenario('six-computers'))
  await sleep(300)
  const at = await page.evaluate(`(() => { const box = document.querySelector('.pk-logs-box')
    return [document.activeElement === box, box.scrollTop, box.scrollLeft] })()`)
  assert.deepEqual(at, [true, 100, 60])
})

both('logs: a Space that goes brings the computers back', {}, async (page) => {
  await page.waitFor(LIVE)
  await openLogs(page)
  await page.act(scenario('unknown-space'))
  await page.waitFor(`document.querySelector('.pk-logs').hidden`)
  await until('the computers', () => shown(page, '.pk-computers'))
})
