// The row at the foot for checks that fail while pasokon is ready, in a real page.

import assert from 'node:assert/strict'
import { setTimeout as sleep } from 'node:timers/promises'
import { reads } from './harness.mjs'
import { active, asked, both, click, isOff, onShow, scenario } from './sidebar-steps.mjs'

const ROW = '.pk-fixes > button'
const titles = (page) => onShow(page, '.pk-fixes .pk-check-title')
const expanded = (page) => page.evaluate(`document.querySelector('${ROW}').getAttribute('aria-expanded')`)

both('the fix row sits last, closed, and takes no focus', { scenario: 'needs-fixing' }, async (page) => {
  await reads(page, ROW, '2 things need fixing')
  assert.equal(await expanded(page), 'false')
  assert.deepEqual(await titles(page), [])
  assert.equal(await active(page), '')
  const last = await page.evaluate(
    `[...document.querySelector('.pk-panel').children].filter((n) => n.getClientRects().length && !n.matches('.pk-sr')).at(-1).classList.contains('pk-fixes')`
  )
  assert.equal(last, true)
})

both('open, the fix row stays open through Snapshots and sends the right requests', { scenario: 'needs-fixing' }, async (page) => {
  await reads(page, ROW, '2 things need fixing')
  await page.act({ click: ROW })
  assert.deepEqual(await titles(page), ['pasokon on PATH', 'Desktop image'])
  await page.act(scenario('needs-fixing'))
  await sleep(300)
  assert.equal(await expanded(page), 'true')
  assert.equal(await active(page), '2 things need fixing')

  await page.clearCalls()
  await click(page, '.pk-fixes', 'Copy')
  await click(page, '.pk-fixes', 'Download image')
  await click(page, '.pk-fixes', 'Check again')
  await sleep(300)
  assert.deepEqual(await asked(page), [
    ['setup.copyCommand', { check: 'path' }],
    ['setup.run', { check: 'image' }],
    ['setup.recheck', null]
  ])

  await page.act(scenario('fixing'))
  await reads(page, ROW, '1 thing needs fixing')
  assert.equal(await expanded(page), 'true')
  assert.deepEqual(await titles(page), ['Desktop image'])
  assert.equal((await onShow(page, '.pk-fixes .pk-progress')).join().includes('42%'), true)
  assert.equal(await active(page), 'Check again')
})

both('the fix row goes when nothing is failed, and its focus goes to Computers', { scenario: 'needs-fixing' }, async (page) => {
  await reads(page, ROW, '2 things need fixing')
  await page.act({ click: ROW })
  await page.act(scenario('status-running'))
  await page.waitFor(`document.querySelector('.pk-fixes').hidden`)
  assert.equal(await active(page), 'Computers')
})

both('health leaving ok puts the whole of Setup on top in place of the fix row', { scenario: 'needs-fixing' }, async (page) => {
  await reads(page, ROW, '2 things need fixing')
  await page.act(scenario('blocked-setup'))
  await page.waitFor(`!document.querySelector('.pk-setup').hidden`)
  assert.equal(await page.evaluate(`document.querySelector('.pk-fixes').hidden`), true)
})

const RESTART = {
  id: 'sidecar',
  title: 'pasokon sidecar',
  status: 'failed',
  detail: 'A new pasokon program is installed. Restart the service to use it. Agents and people working now are interrupted for a moment.',
  fix: { kind: 'action', label: 'Restart service' },
  progress: null
}

/**
 * No scenario has the restart, so the page's own `orca` says it: `window.say(state, checks)` posts
 * that health, which `state.get` and the heartbeat then agree with. `setup.run` and `setup.recheck`
 * are only noted, in `window.pressed`.
 */
const sayByHand = (page) =>
  page.evaluate(`(() => {
    const plugin = window.orca.plugin
    const real = plugin.request
    let snapshot = null
    window.pressed = []
    plugin.request = async (name, input, options) => {
      if (name === 'state.get' && snapshot) return structuredClone(snapshot)
      if (name === 'setup.run' || name === 'setup.recheck') {
        window.pressed.push([name, input ?? null])
        return { ok: true, value: null }
      }
      const answer = await real(name, input, options)
      return name === 'viewer.heartbeat' && snapshot ? { ...answer, rev: snapshot.rev } : answer
    }
    window.say = async (state, checks) => {
      const base = snapshot ?? (await real('state.get'))
      snapshot = { ...base, rev: base.rev + 1, health: { state, checks } }
      window.__pk.post('state.changed', structuredClone(snapshot))
    }
  })()`)
const say = (page, state, checks) => page.evaluate(`window.say(${JSON.stringify(state)}, ${JSON.stringify(checks)})`)

both('a restart pressed in the list is sent once, and the list stays with its buttons off as it restarts', { scenario: 'needs-fixing' }, async (page) => {
  await reads(page, ROW, '2 things need fixing')
  await sayByHand(page)
  await say(page, 'ok', [RESTART])
  await reads(page, ROW, '1 thing needs fixing')
  await page.act({ click: ROW })
  const rows = async () => [...(await titles(page)), ...(await onShow(page, '.pk-fixes .pk-check-detail'))]
  assert.deepEqual(await rows(), [RESTART.title, RESTART.detail])
  await click(page, '.pk-fixes', 'Restart service')

  await say(page, 'checking', [{ ...RESTART, status: 'checking', detail: '' }])
  await sleep(100)
  assert.deepEqual(await rows(), [RESTART.title, RESTART.detail])
  assert.equal(await active(page), 'Restart service')
  assert.equal(await isOff(page, '.pk-fixes', 'Restart service'), true)
  assert.equal(await isOff(page, '.pk-fixes', 'Check again'), true)
  await click(page, '.pk-fixes', 'Restart service')
  await click(page, '.pk-fixes', 'Check again')
  assert.deepEqual(await page.evaluate('window.pressed'), [['setup.run', { check: 'sidecar' }]])

  await say(page, 'ok', [])
  await page.waitFor(`document.querySelector('.pk-fixes').hidden`)
  assert.equal(await active(page), 'Computers')
})
