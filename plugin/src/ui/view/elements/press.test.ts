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
    send: (event: Event) => button.dispatchEvent(event),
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

/** A key as a button gets it: Enter clicks on the way down, Space on the way up, both with `detail` 0. */
const keyEvent = (type: 'keydown', key: string, repeat = false) => Object.assign(new Event(type), { key, repeat })

test('a key that began on another target runs nothing', () => {
  for (const key of ['Enter', ' ']) {
    const button = setUp()
    button.send(keyEvent('keydown', key))
    button.move('bot')
    button.send(keyEvent('keydown', key, true)) // held: what it began on still counts
    button.click(0)
    assert.deepEqual(button.ran, [], key)
    button.send(keyEvent('keydown', key))
    button.click(0)
    assert.deepEqual(button.ran, ['bot'], key)
  }
})

test('a key that was let go elsewhere is forgotten with the focus', () => {
  const button = setUp()
  button.send(keyEvent('keydown', ' '))
  button.send(new Event('blur'))
  button.move('bot')
  button.click(0) // a screen reader
  assert.deepEqual(button.ran, ['bot'])
})

test('other keys press nothing down', () => {
  const button = setUp()
  button.send(keyEvent('keydown', 'Tab'))
  button.move('bot')
  button.click(0)
  assert.deepEqual(button.ran, ['bot'])
})

// The pointer and a key can both be down on one button, each since another moment.
test('a key that goes down during a pointer press leaves that press what it began on', () => {
  const button = setUp()
  button.down() // on app
  button.move('bot')
  button.send(keyEvent('keydown', ' '))
  button.click() // the pointer is let go: it began on app
  assert.deepEqual(button.ran, [])
  button.click(0) // Space is let go: it began on bot
  assert.deepEqual(button.ran, ['bot'])
})

test('a pointer press during a key press leaves the key what it began on', () => {
  const button = setUp()
  button.send(keyEvent('keydown', ' ')) // on app
  button.move('bot')
  button.down()
  button.click()
  assert.deepEqual(button.ran, ['bot'], 'the pointer began on bot')
  button.click(0) // Space is let go: it began on app
  assert.deepEqual(button.ran, ['bot'])
})

test('a key’s click spends the key: a click with no press after it goes by what is there', () => {
  const button = setUp()
  button.send(keyEvent('keydown', 'Enter'))
  button.click(0) // the key's own
  button.move('bot')
  button.click(0) // a screen reader
  assert.deepEqual(button.ran, ['app', 'bot'])
})
