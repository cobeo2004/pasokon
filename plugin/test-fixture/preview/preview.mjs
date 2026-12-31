// Draws a fixture page in headless Chrome, with the real fixture worker behind a stand-in `orca`, so
// a state can be looked at and driven without Orca. It starts its own Chrome on its own temporary
// profile, and closes only that.
//
//   node plugin/test-fixture/preview/preview.mjs --page panel --scenario lease-asks --theme dark --width 280 --out asks.png
//   node plugin/test-fixture/preview/preview.mjs --page tab --width 1280 --act '[{"click":".pk-canvas"},{"type":"ls"}]' --out typed.png
//   node plugin/test-fixture/preview/preview.mjs --batch shots.json     (a list of the same options; 3 pages at once)
//
// Act steps, in page pixels: {"click": [x,y] | "selector"}, {"hover": …}, {"drag": [x1,y1,x2,y2]},
// {"type": "text"}, {"key": "Enter" | "Meta+v" | "Control+Alt"}, {"down": "Shift"}, {"up": "Shift"},
// {"rightclick": …}, {"wheel": [x,y,dx,dy]}, {"wait": ms}, {"resize": [width,height]}, {"freeze": ms},
// {"fixture": {"name": "fixture.act", "input": {…}}}, and {"hold": "lease.take"} / {"release": …},
// which keep an answer back.

import { readFile } from 'node:fs/promises'
import { parseArgs } from 'node:util'
import { takeShots } from './shoot.mjs'

const { values } = parseArgs({
  options: Object.fromEntries(
    ['page', 'scenario', 'theme', 'width', 'height', 'act', 'out', 'batch', 'wait', 'file'].map((name) => [name, { type: 'string' }])
  )
})
const number = (text) => (text === undefined ? undefined : Number(text))
const shots = values.batch
  ? JSON.parse(await readFile(values.batch, 'utf8'))
  : [
      {
        ...values,
        width: number(values.width),
        height: number(values.height),
        wait: number(values.wait),
        act: values.act && [JSON.parse(values.act)].flat()
      }
    ]
if (!values.batch && !values.out) throw new Error('Name the picture with --out <png>.')

const results = await takeShots(shots)
console.log(JSON.stringify(values.batch ? results : results[0], null, 2))
if (results.some((result) => result.threw || result.failed)) process.exitCode = 1
