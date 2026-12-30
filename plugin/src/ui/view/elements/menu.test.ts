import { assert, test } from 'orca/testing'
import { menuMove } from './menu.ts'

test('arrow keys go round the menu, Home and End to its ends', () => {
  assert.equal(menuMove('ArrowDown', 0, 3), 1)
  assert.equal(menuMove('ArrowDown', 2, 3), 0)
  assert.equal(menuMove('ArrowUp', 0, 3), 2)
  assert.equal(menuMove('ArrowUp', 2, 3), 1)
  assert.equal(menuMove('Home', 2, 3), 0)
  assert.equal(menuMove('End', 0, 3), 2)
})

test('from nowhere, down starts at the top and up at the bottom', () => {
  assert.equal(menuMove('ArrowDown', -1, 3), 0)
  assert.equal(menuMove('ArrowUp', -1, 3), 2)
})

test('other keys, and an empty menu, move nothing', () => {
  assert.equal(menuMove('a', 0, 3), null)
  assert.equal(menuMove('Enter', 0, 3), null)
  assert.equal(menuMove('ArrowDown', 0, 0), null)
})
