// The sidebar's own parts at 280 px and in both themes: nothing reaches past the sides, and every
// word is readable.

import assert from 'node:assert/strict'
import { setTimeout as sleep } from 'node:timers/promises'
import { check, reads, scenario } from './harness.mjs'
import { faintest, wide } from './panel-look.check.mjs'
import { act, click, refuse } from './sidebar-steps.mjs'

const LONG = 'Quarterly reconciliation and reporting scratch machine no'
const MEMORY = 'Not enough memory to start another computer.'

const roomList = async (page, code) => {
  await reads(page, '.pk-heading', 'app')
  if (code) await page.act(refuse(code, MEMORY))
  await click(page, '.pk-overlay', 'Start')
  await page.waitFor(`!document.querySelector('.pk-room').hidden`)
}

/** Each state by its scenario and what brings it about. */
const STATES = [
  ['setup blocked', 'blocked-setup'],
  ['setup with a long command', 'long-setup'],
  ['setup checking', 'checking'],
  ['a download', 'downloading'],
  ['long names, Start one and left over', 'long-names'],
  [
    'a question about a long name',
    'long-names',
    async (page) => {
      await click(page, '.pk-orphan', 'Stop')
    }
  ],
  [
    'a question in a removed workspace’s row',
    'long-names',
    async (page) => {
      await click(page, '.pk-removed', 'Delete…')
    }
  ],
  [
    'the form with every error',
    'status-running',
    async (page) => {
      await click(page, '.pk-new', 'New computer')
      await page.act({ click: '#pk-where-remote' })
      await click(page, '.pk-form', 'Create')
    }
  ],
  [
    'the form refused',
    'status-running',
    async (page) => {
      await click(page, '.pk-new', 'New computer')
      await page.act({ type: 'x' })
      await page.act(refuse('invalid_input', `${LONG}: ${'https://example.invalid/'.repeat(4)}`))
      await click(page, '.pk-form', 'Create')
    }
  ],
  ['the limit list', 'limit-reached', (page) => roomList(page)],
  [
    'the memory list and its question',
    'limit-reached',
    async (page) => {
      await roomList(page, 'not_enough_memory')
      await click(page, '.pk-room-row', 'Stop…')
    }
  ],
  [
    'logs with long lines',
    'agent-working',
    async (page) => {
      await page.act(act({ do: 'logs', lines: ['x'.repeat(400), 'short'], truncated: true }))
      await page.act({ click: '.pk-menu > button' })
      await page.evaluate(`[...document.querySelectorAll('.pk-menu-item')].find((n) => n.firstElementChild.textContent === 'Logs').click()`)
      await page.waitFor(`document.querySelector('.pk-logs-box').textContent !== ''`)
    }
  ],
  [
    'the fix row open, with long words and a long command',
    'long-fixes',
    async (page) => {
      await page.act({ click: '.pk-fixes > button' })
    }
  ],
  [
    'the fix row open with a download',
    'needs-fixing',
    async (page) => {
      await page.act({ click: '.pk-fixes > button' })
      await page.act(scenario('fixing'))
      await reads(page, '.pk-fixes > button', '1 thing needs fixing')
    }
  ],
  [
    'lost contact over setup',
    'blocked-setup',
    async (page) => {
      await page.act(act({ do: 'offline' }))
      await reads(page, '.pk-setup .pk-part-heading', 'Lost contact with pasokon. Trying again…')
    }
  ]
]

async function reached(page, run) {
  await page.waitFor(`document.querySelector('.pk-panel').textContent.length > 40`)
  await sleep(200)
  await run?.(page)
  await sleep(300)
}

for (const [name, from, run] of STATES) {
  check(`nothing scrolls sideways at 280 px: ${name}`, { scenario: from, width: 280 }, async (page) => {
    await reached(page, run)
    assert.deepEqual(await wide(page), [0, []])
  })
  for (const theme of ['light', 'dark']) {
    check(`text is readable in ${theme}: ${name}`, { scenario: from, theme }, async (page) => {
      await reached(page, run)
      const [found, text] = await faintest(page)
      assert.ok(found >= 4.5, `"${text}" is ${found.toFixed(1)}:1`)
    })
  }
}
