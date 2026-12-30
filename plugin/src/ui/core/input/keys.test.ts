import { assert, test } from 'orca/testing'
import type { InputEvent, Modifier } from '../../../protocol.ts'
import { createKeys, SEND_KEYS, type KeyPress } from './keys.ts'

/** A KeyboardEvent's fields, with the flags a browser would set for the keys named in `held`. */
function on(code: string, key = code, held: ('shift' | 'control' | 'option' | 'command')[] = [], repeat = false): KeyPress {
  return {
    code,
    key,
    repeat,
    shiftKey: held.includes('shift'),
    ctrlKey: held.includes('control'),
    altKey: held.includes('option'),
    metaKey: held.includes('command')
  }
}

const down = (key: string, code: string, mods: Modifier[] = [], repeat = false): InputEvent => ({
  kind: 'key',
  key,
  code,
  down: true,
  repeat,
  mods
})
const up = (key: string, code: string, mods: Modifier[] = []): InputEvent => ({
  kind: 'key',
  key,
  code,
  down: false,
  repeat: false,
  mods
})

/** What would still be down on the Space after these events. */
function stuck(events: InputEvent[]): string[] {
  const held = new Set<string>()
  for (const e of events) if (e.kind === 'key') e.down ? held.add(e.code) : held.delete(e.code)
  return [...held]
}

const leftDown = () => on('MetaLeft', 'Meta', ['command'])
const rightDown = () => on('MetaRight', 'Meta', ['command'])

test('macOS guests get Command from both keys', () => {
  const keys = createKeys('macos')
  assert.deepEqual(keys.down(leftDown()), [down('Meta', 'MetaLeft', ['meta'])])
  assert.deepEqual(keys.down(rightDown()), [down('Meta', 'MetaRight', ['meta'])])
  assert.deepEqual(keys.mods(on('', '', ['command'])), ['meta'])
})

test('left Command is Control on Linux and Windows guests', () => {
  for (const guest of ['linux', 'windows'] as const) {
    const keys = createKeys(guest)
    assert.deepEqual(keys.down(leftDown()), [down('Control', 'ControlLeft', ['control'])])
    assert.deepEqual(keys.mods(on('', '', ['command'])), ['control'], 'a Command click is a Control click')
    assert.deepEqual(keys.up(on('MetaLeft', 'Meta')).events, [up('Control', 'ControlLeft')])
  }
})

test('right Command without left is Super, for clicks and drags too', () => {
  const keys = createKeys('linux')
  assert.deepEqual(keys.down(rightDown()), [down('Meta', 'MetaRight', ['meta'])])
  assert.deepEqual(keys.mods(on('', '', ['command'])), ['meta'])
  assert.deepEqual(keys.up(on('MetaRight', 'Meta')).events, [up('Meta', 'MetaRight')])
})

test('right Command+L is Super+L', () => {
  const keys = createKeys('linux')
  const events = [
    ...keys.down(rightDown()),
    ...keys.down(on('KeyL', 'l', ['command'])),
    ...keys.up(on('MetaRight', 'Meta')).events
  ]
  assert.deepEqual(events, [
    down('Meta', 'MetaRight', ['meta']),
    down('l', 'KeyL', ['meta']),
    up('l', 'KeyL', ['meta']),
    up('Meta', 'MetaRight')
  ])
})

test('both Command keys together are Control', () => {
  const leftFirst = createKeys('linux')
  leftFirst.down(leftDown())
  assert.deepEqual(leftFirst.down(rightDown()), [down('Control', 'ControlRight', ['control'])])
  assert.deepEqual(leftFirst.mods(on('', '', ['command'])), ['control'])

  const rightFirst = createKeys('linux')
  rightFirst.down(rightDown())
  assert.deepEqual(rightFirst.down(leftDown()), [down('Control', 'ControlLeft', ['control'])])
  assert.deepEqual(rightFirst.mods(on('', '', ['command'])), ['control'])
  // Each release still matches its own press.
  assert.deepEqual(rightFirst.up(on('MetaLeft', 'Meta', ['command'])).events, [up('Control', 'ControlLeft', ['meta'])])
  assert.deepEqual(rightFirst.up(on('MetaRight', 'Meta')).events, [up('Meta', 'MetaRight')])
})

test('a release sends what its press sent', () => {
  const keys = createKeys('linux')
  keys.down(on('KeyA', 'a'))
  assert.deepEqual(keys.down(on('KeyA', 'A', ['shift'], true)), [down('A', 'KeyA', ['shift'], true)])
  assert.deepEqual(keys.up(on('KeyA', 'A', ['shift'])).events, [up('a', 'KeyA', ['shift'])])

  keys.down(leftDown())
  keys.down(rightDown()) // sent as Control, because left was down
  keys.up(on('MetaLeft', 'Meta', ['command']))
  assert.deepEqual(keys.up(on('MetaRight', 'Meta')).events, [up('Control', 'ControlRight')])
})

test('Command+C leaves nothing held, though the browser gives no keyup for C', () => {
  for (const guest of ['linux', 'macos'] as const) {
    const keys = createKeys(guest)
    const events = [
      ...keys.down(leftDown()),
      ...keys.down(on('KeyC', 'c', ['command'])),
      ...keys.up(on('MetaLeft', 'Meta')).events
    ]
    assert.deepEqual(stuck(events), [])
    assert.equal(events.length, 4)
  }
})

test('a repeat of a press that was never sent is ignored: it began before control did', () => {
  const keys = createKeys('linux')
  const repeat = on('Enter', 'Enter', [], true)
  assert.deepEqual(keys.down(repeat), [])
  assert.deepEqual(keys.up(on('Enter')).events, [])
  assert.equal(keys.down(on('Enter')).length, 1)
  assert.equal(keys.down(repeat).length, 1)
  keys.up(on('Enter'))
  assert.deepEqual(keys.down(repeat), [], 'let go since')
  keys.down(on('Enter'))
  keys.reset()
  assert.deepEqual(keys.down(repeat), [], 'forgotten since')
})

test('while Command is down every press and repeat is a whole tap, and a late keyup is ignored', () => {
  const keys = createKeys('linux')
  keys.down(leftDown())
  const first = keys.down(on('KeyV', 'v', ['command']))
  const again = keys.down(on('KeyV', 'v', ['command'], true))
  assert.deepEqual(first, [down('v', 'KeyV', ['control']), up('v', 'KeyV', ['control'])])
  assert.deepEqual(again, [down('v', 'KeyV', ['control'], true), up('v', 'KeyV', ['control'])])
  assert.deepEqual(keys.up(on('KeyV', 'v', ['command'])).events, [])
})

test('other modifiers are held as usual while Command is down', () => {
  const keys = createKeys('linux')
  keys.down(leftDown())
  assert.deepEqual(keys.down(on('ShiftLeft', 'Shift', ['command', 'shift'])), [down('Shift', 'ShiftLeft', ['shift', 'control'])])
  assert.deepEqual(keys.up(on('ShiftLeft', 'Shift', ['command'])).events, [up('Shift', 'ShiftLeft', ['control'])])
})

test('releasing Command releases a key pressed before it, whose keyup may be lost', () => {
  const keys = createKeys('linux')
  keys.down(on('KeyA', 'a'))
  keys.down(on('ShiftLeft', 'Shift', ['shift']))
  keys.down(on('MetaLeft', 'Meta', ['command', 'shift']))
  const released = keys.up(on('MetaLeft', 'Meta', ['shift'])).events
  assert.deepEqual(released, [up('a', 'KeyA', ['shift']), up('Control', 'ControlLeft', ['shift'])])
  assert.deepEqual(keys.up(on('KeyA', 'a', ['shift'])).events, [], 'its late keyup is ignored')
  assert.equal(keys.up(on('ShiftLeft', 'Shift')).events.length, 1, 'Shift is still its own')
})

/** Presses the keys in order and lets them go in `order`; true if the last release said leave. */
function chord(codes: string[], order: string[], keys = createKeys('linux')): boolean[] {
  for (const code of codes) keys.down(on(code))
  return order.map((code) => keys.up(on(code)).leave)
}

test('Control+Option pressed and released alone leaves, once both are up', () => {
  assert.deepEqual(chord(['ControlLeft', 'AltLeft'], ['AltLeft', 'ControlLeft']), [false, true])
  assert.deepEqual(chord(['AltRight', 'ControlRight'], ['AltRight', 'ControlRight']), [false, true])
})

test('the release that leaves still lets the key go on the Space', () => {
  const keys = createKeys('linux')
  keys.down(on('ControlLeft', 'Control', ['control']))
  keys.down(on('AltLeft', 'Alt', ['control', 'option']))
  keys.up(on('AltLeft', 'Alt', ['control']))
  assert.deepEqual(keys.up(on('ControlLeft', 'Control')), { events: [up('Control', 'ControlLeft')], leave: true })
})

test('any other key cancels leaving, until the next clean press', () => {
  const keys = createKeys('linux')
  const both = ['ControlLeft', 'AltLeft']
  keys.down(on('ControlLeft'))
  keys.down(on('AltLeft'))
  keys.down(on('KeyT'))
  keys.up(on('KeyT'))
  keys.up(on('AltLeft'))
  assert.equal(keys.up(on('ControlLeft')).leave, false, 'a key in between')

  assert.ok(!chord(['KeyT', ...both], [...both, 'KeyT'], keys).includes(true), 'a key held from before')
  assert.ok(!chord(['ShiftLeft', ...both], [...both, 'ShiftLeft'], keys).includes(true), 'Shift')
  assert.ok(!chord(['MetaLeft', 'AltLeft'], ['AltLeft', 'MetaLeft'], keys).includes(true), 'Command is not Control')
  assert.deepEqual(chord(both, both, keys), [false, true])
})

test('Control or Option alone, or one after the other, does not leave', () => {
  assert.deepEqual(chord(['ControlLeft'], ['ControlLeft']), [false])
  assert.deepEqual(chord(['AltLeft'], ['AltLeft']), [false])
  const keys = createKeys('linux')
  chord(['ControlLeft'], ['ControlLeft'], keys)
  assert.deepEqual(chord(['AltLeft'], ['AltLeft'], keys), [false])
})

test('each Caps Lock event macOS gives is one whole press', () => {
  const keys = createKeys('linux')
  const tap = [down('CapsLock', 'CapsLock'), up('CapsLock', 'CapsLock')]
  assert.deepEqual(keys.down(on('CapsLock')), tap, 'going on: macOS gives only a keydown')
  assert.deepEqual(keys.up(on('CapsLock')), { events: tap, leave: false }, 'going off: only a keyup')
  assert.deepEqual(keys.down(on('CapsLock', 'CapsLock', [], true)), [])
})

test('with Caps Lock on, Control+Option still leaves', () => {
  const keys = createKeys('linux')
  keys.down(on('CapsLock'))
  assert.deepEqual(chord(['ControlLeft', 'AltLeft'], ['AltLeft', 'ControlLeft'], keys), [false, true])
  keys.down(on('ControlLeft'))
  keys.down(on('AltLeft'))
  keys.up(on('CapsLock')) // turned off in the middle of the chord
  keys.up(on('AltLeft'))
  assert.equal(keys.up(on('ControlLeft')).leave, true)
})

test('after reset nothing is remembered, and a keyup with no press sends nothing', () => {
  const keys = createKeys('linux')
  keys.down(on('KeyA', 'a'))
  keys.down(rightDown())
  keys.reset()
  assert.deepEqual(keys.up(on('KeyA', 'a')).events, [])
  assert.deepEqual(keys.mods(on('', '', ['command'])), ['control'])
  assert.deepEqual(keys.up(on('KeyZ', 'z')), { events: [], leave: false })
})

test('modifiers are listed once each', () => {
  const keys = createKeys('linux')
  assert.deepEqual(keys.mods(on('', '', ['command', 'control', 'option', 'shift'])), ['shift', 'control', 'alt'])
  assert.deepEqual(keys.mods(on('', '')), [])
})

test('the Send keys list', () => {
  assert.deepEqual(
    SEND_KEYS.map((entry) => entry.label),
    ['Ctrl+W', 'Ctrl+T', 'Ctrl+N', 'Ctrl+Q', 'Alt+Tab', 'Super', 'Print Screen']
  )
  for (const entry of SEND_KEYS) assert.deepEqual(stuck(entry.events), [], entry.label)
  assert.deepEqual(SEND_KEYS[0]!.events, [
    down('Control', 'ControlLeft', ['control']),
    down('w', 'KeyW', ['control']),
    up('w', 'KeyW', ['control']),
    up('Control', 'ControlLeft')
  ])
  assert.deepEqual(SEND_KEYS[5]!.events, [down('Meta', 'MetaLeft', ['meta']), up('Meta', 'MetaLeft')])
})
