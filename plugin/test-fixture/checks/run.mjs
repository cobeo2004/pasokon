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

const only = process.argv[2]
const chosen = checks.filter((c) => !only || c.name.includes(only))
const preview = await launch()
const failures = new Map()
try {
  let next = 0
  const lane = async () => {
    for (let i = next++; i < chosen.length; i = next++) {
      const { name, options, run } = chosen[i]
      let page
      try {
        page = await preview.open(options)
        await run(page)
        assert.deepEqual(page.errors, [], 'the page reported errors')
      } catch (error) {
        failures.set(i, error)
      } finally {
        await page?.close()
      }
    }
  }
  await Promise.all([lane(), lane(), lane()])
} finally {
  await preview.close()
}
chosen.forEach(({ name }, i) => {
  console.log(`${failures.has(i) ? '✖' : '✔'} ${name}`)
  if (failures.has(i)) console.log(String(failures.get(i).stack ?? failures.get(i)).replace(/^/gm, '    '))
})
console.log(`${chosen.length} checks, ${chosen.length - failures.size} passed, ${failures.size} failed`)
if (failures.size) process.exitCode = 1
