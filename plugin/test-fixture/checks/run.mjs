// Drives the fixture pages in headless Chrome and checks what only a DOM can show. The decisions
// behind these have their own tests beside the code. Every *.check.mjs beside this file is run.
// Run: node plugin/test-fixture/checks/run.mjs [part of a check's name]

import assert from 'node:assert/strict'
import { readdirSync } from 'node:fs'
import { launch } from '../preview/launch.mjs'
import { checks } from './harness.mjs'

for (const name of readdirSync(new URL('.', import.meta.url)).sort()) {
  if (name.endsWith('.check.mjs')) await import(`./${name}`)
}

/** A check that has not ended by now, its page opened and closed included, has failed. */
const LIMIT_MS = 120_000

let gaveUp = false

/** Runs one check on a page of its own and closes it, all within the limit. */
async function runOne(preview, { name, options, run }) {
  let page
  /** Pages the check opened beside its first one. */
  const others = []
  const beside = async (more = {}) => {
    const other = await preview.open({ ...options, ...more, beside: page })
    others.push(other)
    return other
  }
  let late = false
  let timer
  const overdue = new Promise((_, failed) => {
    timer = setTimeout(() => {
      late = gaveUp = true
      failed(new Error(`${name} took longer than ${LIMIT_MS / 1000} s`))
    }, LIMIT_MS)
  })
  const whole = (async () => {
    try {
      page = await preview.open(options)
      if (late) return
      await run(page, beside)
      assert.deepEqual([page, ...others].flatMap((one) => one.errors), [], 'the page reported errors')
    } finally {
      for (const other of others) await other.close()
      await page?.close()
    }
  })()
  try {
    await Promise.race([whole, overdue])
  } finally {
    clearTimeout(timer)
    // Given up on: its page is closed without being waited for, which also stops its worker.
    if (late) page?.close().catch(() => {})
  }
}

const only = process.argv[2]
const chosen = checks.filter((c) => !only || c.name.includes(only))

async function runChosen() {
  const starting = launch()
  let stopped = false
  // Chrome and its profile are this run's own, so they go before it does. A second signal does not wait.
  for (const [signal, number] of [['SIGINT', 2], ['SIGTERM', 15]]) {
    process.once(signal, () => {
      stopped = true
      starting.then((preview) => preview.close()).finally(() => process.exit(128 + number))
    })
  }
  const preview = await starting
  const failures = new Map()
  try {
    let next = 0
    const lane = async () => {
      for (let i = next++; i < chosen.length && !stopped; i = next++) {
        try {
          await runOne(preview, chosen[i])
        } catch (error) {
          failures.set(i, error)
        }
      }
    }
    await Promise.all([lane(), lane(), lane()])
  } finally {
    await preview.close()
  }
  if (stopped) return
  chosen.forEach(({ name }, i) => {
    console.log(`${failures.has(i) ? '✖' : '✔'} ${name}`)
    if (failures.has(i)) console.log(String(failures.get(i).stack ?? failures.get(i)).replace(/^/gm, '    '))
  })
  console.log(`${chosen.length} checks, ${chosen.length - failures.size} passed, ${failures.size} failed`)
  if (failures.size) process.exitCode = 1
  // What a given-up check was doing may still hold the process open. Leave once the output is out.
  if (gaveUp) process.stdout.write('', () => process.exit())
}

if (chosen.length) await runChosen()
else {
  console.log(`No check's name has "${only}".`)
  process.exitCode = 1
}
