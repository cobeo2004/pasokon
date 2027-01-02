// The page key on the real pages: a key that changed, a Mac that cannot encrypt, and a request that
// did not come from the page. Only the sidebar adds a computer or shows its log.

import assert from 'node:assert/strict'
import { setTimeout as sleep } from 'node:timers/promises'
import { check, control, HELD, LIVE, reads, shown, went, YOURS } from './harness.mjs'
import { click, openLogs } from './sidebar-steps.mjs'

const act = (input) => ({ fixture: { name: 'fixture.act', input } })
const strip = (page) => page.evaluate(`document.querySelector('.pk-strip-text').textContent`)

/** Each request of these that was asked, and whether the worker's key came with it. */
const asked = async (page, of = 'lease.') =>
  (await page.calls()).filter((call) => call.name.startsWith(of)).map((call) => [call.name, call.keyed === true])

async function take(page) {
  await page.clearCalls()
  await page.act({ click: '.pk-take' })
  await page.waitFor(HELD, { what: 'control' })
}

async function typeAndHandBack(page) {
  await page.act({ type: 'ls' })
  await page.act({ click: '.pk-hand-back' })
  await page.act({ click: '.pk-send' })
  await reads(page, '.pk-strip-text', 'No agent active')
  assert.deepEqual((await went(page)).filter((event) => event.startsWith('Key')), ['KeyL+', 'KeyL-', 'KeyS+', 'KeyS-'])
}

/** The page opened anew, as it is on a Mac that cannot encrypt: with no key to read. */
async function openAgain(page) {
  await page.evaluate('window.openedBefore = true; setTimeout(() => location.reload(), 0)')
  await sleep(400)
  await page.waitFor(`window.openedBefore === undefined && ${LIVE}`, { ms: 8000, what: 'the page to open again' })
}

for (const kind of ['panel', 'tab']) {
  const here = (name, run) => check(`page key: ${name} (${kind})`, { page: kind }, run)

  here('control is taken and handed back right after the key changed', async (page) => {
    await page.waitFor(LIVE)
    await page.act(act({ do: 'page_key' }))
    await take(page)
    assert.deepEqual(await asked(page), [['lease.take', false], ['lease.take', true]], 'refused once, then answered')
    await page.act(act({ do: 'page_key' }))
    await page.clearCalls()
    await typeAndHandBack(page)
    assert.deepEqual(await asked(page), [['lease.handBack', false], ['lease.handBack', true]])
  })

  here('control is taken and handed back on a Mac that cannot encrypt', async (page) => {
    await page.waitFor(LIVE)
    await page.act(act({ do: 'no_secrets' }))
    await openAgain(page)
    assert.equal(await page.evaluate(`window.orca.secrets.get('pageKey').then(() => 'read', () => 'failed')`), 'failed')
    await take(page)
    await typeAndHandBack(page)
    assert.deepEqual(await asked(page), [['lease.take', false], ['lease.handBack', false]], 'each asked once')
  })

  here('a hand back sent past the page does not end the person’s control', async (page) => {
    await control(page)
    for (const pageKey of [undefined, '', 'wrong-key']) {
      const input = JSON.stringify({ spaceId: 'app', epoch: 2, note: '', pageKey })
      const answer = await page.evaluate(`window.orca.plugin.request('lease.handBack', ${input})`)
      assert.equal(answer.error?.code, 'not_from_page')
    }
    await sleep(300)
    assert.equal(await strip(page), YOURS)
    await page.clearCalls()
    await typeAndHandBack(page)
  })
}

/** One computer running, so there is room for another. */
const ROOM = { page: 'panel', scenario: 'status-running' }

/** Makes a computer from the New computer form, and sees that there is one of it and no form. */
async function add(page) {
  await click(page, '.pk-new', 'New computer')
  await page.waitFor(`document.activeElement.id === 'pk-new-name'`, { what: 'focus on Name' })
  await page.act({ type: 'Scratch' })
  await page.clearCalls()
  await click(page, '.pk-form', 'Create')
  await reads(page, '.pk-heading', 'Scratch')
  await sleep(300)
  const made = `[...document.querySelectorAll('.pk-computer')].filter((n) => n.textContent.includes('Scratch')).length`
  assert.deepEqual([await page.evaluate(made), await shown(page, '.pk-form')], [1, false])
}

async function readLog(page) {
  await page.clearCalls()
  await openLogs(page)
  await sleep(300)
  assert.deepEqual(
    [await page.evaluate(`document.querySelector('.pk-logs .pk-part-heading').textContent`), await shown(page, '.pk-logs .pk-refused')],
    ['Logs for Scratch', false]
  )
}

check('page key: a computer is added and its log opened right after the key changed (panel)', ROOM, async (page) => {
  await page.waitFor(LIVE)
  await page.act(act({ do: 'page_key' }))
  await add(page)
  assert.deepEqual(await asked(page, 'space.'), [['space.create', false], ['space.create', true]], 'refused once, then made')
  await page.act(act({ do: 'page_key' }))
  await readLog(page)
  assert.deepEqual(await asked(page, 'space.'), [['space.logs', false], ['space.logs', true]])
})

check('page key: a computer is added and its log opened on a Mac that cannot encrypt (panel)', ROOM, async (page) => {
  await page.waitFor(LIVE)
  await page.act(act({ do: 'no_secrets' }))
  await openAgain(page)
  await add(page)
  assert.deepEqual(await asked(page, 'space.'), [['space.create', false]], 'asked once')
  await readLog(page)
  assert.deepEqual(await asked(page, 'space.'), [['space.logs', false]], 'asked once')
})
