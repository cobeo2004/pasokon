import { assert, test } from 'orca/testing'
import { onPress } from './press.ts'

/** A button whose target a test moves, and what running it did. `detail` 0 is a click with no press. */
function setUp(first: string | null = 'app') {
  const button = new EventTarget()
  let target = first
  const ran: string[] = []
  onPress(button as HTMLElement, () => target, (on) => ran.push(on))
  return {
    ran,
    move: (next: string | null) => void (target = next),
    down: () => button.dispatchEvent(new Event('pointerdown')),
    click: (detail = 1) => button.dispatchEvent(new CustomEvent('click', { detail }))
  }
}

test('a press and release on one target runs it', () => {
  const button = setUp()
  button.down()
  button.click()
  assert.deepEqual(button.ran, ['app'])
})

test('a press that began on another target runs nothing', () => {
  const button = setUp()
  button.down()
  button.move('bot')
  button.click()
  assert.deepEqual(button.ran, [])
  button.down()
  button.click()
  assert.deepEqual(button.ran, ['bot'])
})

test('a click with no press is judged by what is there now', () => {
  const button = setUp()
  button.down() // an earlier press that was dragged away
  button.move('bot')
  button.click(0)
  assert.deepEqual(button.ran, ['bot'])
})

test('with no target nothing runs, however it is pressed', () => {
  const button = setUp(null)
  button.down()
  button.click()
  button.click(0)
  button.move('app')
  button.click() // the press began with nothing there
  assert.deepEqual(button.ran, [])
})
