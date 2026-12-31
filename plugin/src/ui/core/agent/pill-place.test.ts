import { assert, test } from 'orca/testing'
import { pillPlace } from './pill-place.ts'

const PICTURE = { width: 400, height: 250 }
const PILL = { width: 60, height: 18 }
const place = (x: number, y: number, picture = PICTURE) => pillPlace({ x, y }, picture, PILL)

test('the word sits 16 px right of and 18 px below the point', () => {
  assert.deepEqual(place(100, 80), { left: 116, top: 98 })
})

test('it flips to the left, or above, where it would pass the edge', () => {
  assert.deepEqual(place(380, 80), { left: 380 - 16 - 60, top: 98 })
  assert.deepEqual(place(100, 240), { left: 116, top: 240 - 18 - 18 })
})

test('it is kept 4 px inside in all four corners', () => {
  assert.deepEqual(place(0, 0), { left: 16, top: 18 })
  assert.deepEqual(place(400, 0), { left: 324, top: 18 })
  assert.deepEqual(place(0, 250), { left: 16, top: 214 })
  assert.deepEqual(place(400, 250), { left: 324, top: 214 })
})

test('a flip happens only past the edge; short of it the word keeps its side and its 4 px', () => {
  // Ends exactly at the edge, so it does not flip, and moves 4 px in.
  assert.deepEqual(place(400 - 60 - 16, 250 - 18 - 18), { left: 336, top: 228 })
  // One further and it does.
  assert.deepEqual(place(400 - 60 - 16 + 1, 250 - 18 - 18 + 1), { left: 249, top: 179 })
})

test('in a picture narrower than the word it starts 4 px in, so its beginning is read', () => {
  assert.equal(place(10, 80, { width: 50, height: 250 }).left, 4)
  assert.equal(place(49, 80, { width: 50, height: 250 }).left, 4)
  assert.equal(place(10, 5, { width: 400, height: 12 }).top, 4)
})

test('with no place the word is 8 px from the left and the bottom', () => {
  assert.deepEqual(pillPlace(null, PICTURE, PILL), { left: 8, top: 250 - 8 - 18 })
  assert.deepEqual(pillPlace(null, { width: 50, height: 250 }, PILL), { left: 4, top: 224 })
  assert.deepEqual(pillPlace(null, { width: 400, height: 20 }, PILL), { left: 8, top: 4 })
})
