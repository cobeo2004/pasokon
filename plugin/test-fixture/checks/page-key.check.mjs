// The page key on the real pages: a key that changed, a Mac that cannot encrypt, and a request that
// did not come from the page.

import assert from 'node:assert/strict'
import { setTimeout as sleep } from 'node:timers/promises'
import { check, control, HELD, LIVE, reads, went, YOURS } from './harness.mjs'

const act = (input) => ({ fixture: { name: 'fixture.act', input } })
const strip = (page) => page.evaluate(`document.querySelector('.pk-strip-text').textContent`)

/** Each move of the lease that was asked, and whether the worker's key came with it. */
const asked = async (page) =>
  (await page.calls()).filter((call) => call.name.startsWith('lease.')).map((call) => [call.name, call.keyed === true])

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
