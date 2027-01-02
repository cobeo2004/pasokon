import { assert, test } from 'orca/testing'
import { drawnRect, inside, scrollDelta, toPoint } from './geometry.ts'

const box = { left: 100, top: 50, width: 400, height: 400 }

test('a wide picture is letterboxed above and below', () => {
  assert.deepEqual(drawnRect(box, { width: 1280, height: 800 }), { left: 100, top: 125, width: 400, height: 250 })
})

test('a tall picture is letterboxed left and right', () => {
  assert.deepEqual(drawnRect(box, { width: 800, height: 1600 }), { left: 200, top: 50, width: 200, height: 400 })
})

test('a resized frame moves the drawn rectangle', () => {
  const before = drawnRect(box, { width: 1280, height: 800 })
  const after = drawnRect(box, { width: 960, height: 960 })
  assert.deepEqual(after, { left: 100, top: 50, width: 400, height: 400 })
  assert.notDeepEqual(before, after)
})

test('the edges are 0 and 1, and anything outside is limited to them', () => {
  const rect = drawnRect(box, { width: 1280, height: 800 })
  assert.deepEqual(toPoint(100, 125, rect), { x: 0, y: 0 })
  assert.deepEqual(toPoint(500, 375, rect), { x: 1, y: 1 })
  assert.deepEqual(toPoint(300, 250, rect), { x: 0.5, y: 0.5 })
  assert.deepEqual(toPoint(0, 9999, rect), { x: 0, y: 1 })
})

test('a point in the letterbox is outside, the picture and its edges are inside', () => {
  const rect = drawnRect(box, { width: 1280, height: 800 })
  assert.equal(inside(300, 100, rect), false, 'above')
  assert.equal(inside(300, 400, rect), false, 'below')
  assert.equal(inside(99, 250, rect), false, 'left of the box')
  assert.equal(inside(100, 125, rect), true, 'top left corner')
  assert.equal(inside(500, 375, rect), true, 'bottom right corner')
  assert.equal(inside(300, 250, rect), true)
})

test('pixel ratios 1 and 2 give the same fractions', () => {
  const frame = { width: 1280, height: 800 }
  const at = (ratio: number) => {
    const scaled = {
      left: box.left * ratio,
      top: box.top * ratio,
      width: box.width * ratio,
      height: box.height * ratio
    }
    return toPoint(200 * ratio, 200 * ratio, drawnRect(scaled, frame))
  }
  assert.deepEqual(at(1), at(2))
})

test('with no picture yet nothing is inside and no number is broken', () => {
  const rect = drawnRect(box, { width: 0, height: 0 })
  assert.equal(inside(300, 250, rect), false)
  assert.deepEqual(toPoint(300, 250, rect), { x: 0, y: 0 })
})

test('a wheel movement is sent in CSS pixels, down and right positive', () => {
  assert.deepEqual(scrollDelta({ deltaX: 3, deltaY: -40, deltaMode: 0 }), { dx: 3, dy: -40 })
  assert.deepEqual(scrollDelta({ deltaX: 0, deltaY: 3, deltaMode: 1 }), { dx: 0, dy: 48 })
  assert.deepEqual(scrollDelta({ deltaX: 0, deltaY: 1, deltaMode: 2 }), { dx: 0, dy: 800 })
})
