// A scripted run of the agent's pointer: one action a second through every kind, over the moving
// picture, with a picture taken as each one plays.
//
//   node plugin/test-fixture/preview/agent-run.mjs <folder> [panel|tab]

import { join, resolve } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { LIVE } from '../checks/harness.mjs'
import { launch } from './launch.mjs'

const RUN = [
  { kind: 'move', x: 0.2, y: 0.25 },
  { kind: 'click', x: 0.45, y: 0.4 },
  { kind: 'double_click', x: 0.6, y: 0.3 },
  { kind: 'right_click', x: 0.7, y: 0.55 },
  { kind: 'drag', x: 0.25, y: 0.6, toX: 0.65, toY: 0.75 },
  { kind: 'scroll', x: 0.5, y: 0.5 },
  { kind: 'type', x: 0.4, y: 0.45 },
  { kind: 'key', x: 0.4, y: 0.45 }
]

const [folder, kind = 'tab'] = process.argv.slice(2)
if (!folder) throw new Error('Name the folder the pictures go to.')

const preview = await launch()
// Chrome and its profile are this run's own, so they go before it does.
const stop = () => void preview.close().finally(() => process.exit(130))
process.once('SIGINT', stop)
process.once('SIGTERM', stop)
try {
  const page = await preview.open({ page: kind, ...(kind === 'panel' && { width: 480 }) })
  await page.waitFor(LIVE, { what: 'a picture' })
  for (const [i, action] of RUN.entries()) {
    await page.act({ fixture: { name: 'fixture.act', input: { do: 'agent', actions: [action] } } })
    await sleep(120)
    await page.screenshot(join(folder, `run-${kind}-${i + 1}-${action.kind}.png`))
    await sleep(700)
  }
  if (page.errors.length) throw new Error(page.errors.join('\n'))
  console.log(`${RUN.length} pictures in ${resolve(folder)}`)
} finally {
  await preview.close()
}
