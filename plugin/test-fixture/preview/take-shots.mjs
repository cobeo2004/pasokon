// Takes the listed shots into a folder, one PNG each. Every *.mjs in shots/ is a list, and its
// default export is preview options, each with a `name`. The pictures are never committed.
//
//   node plugin/test-fixture/preview/take-shots.mjs <folder>                  all of them
//   node plugin/test-fixture/preview/take-shots.mjs <folder> lease-asks 18-   those named like one of these

import { readdirSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { takeShots } from './shoot.mjs'

const [folder, ...parts] = process.argv.slice(2)
if (!folder) throw new Error('Name the folder the pictures go to.')

const shots = []
for (const list of readdirSync(new URL('./shots/', import.meta.url)).sort()) {
  if (list.endsWith('.mjs')) shots.push(...(await import(`./shots/${list}`)).default)
}
const unknown = parts.filter((part) => !shots.some((shot) => shot.name.includes(part)))
if (unknown.length) throw new Error(`No shot is named like ${unknown.join(', ')}.`)
const chosen = shots.filter((shot) => parts.length === 0 || parts.some((part) => shot.name.includes(part)))

const results = await takeShots(chosen.map((shot) => ({ ...shot, out: join(folder, `${shot.name}.png`) })))
const bad = results.filter((result) => result.failed || result.threw || result.errors.length)
for (const result of bad) console.log(`✖ ${result.out}: ${result.failed ?? result.errors.join('; ')}`)
console.log(`${results.length} shots, ${bad.length} with errors, in ${resolve(folder)}`)
if (bad.length) process.exitCode = 1
