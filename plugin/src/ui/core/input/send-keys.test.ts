import { assert, test } from 'orca/testing'
import type { InputEvent, Modifier } from '../../../protocol.ts'
import { sendKeysFor } from './send-keys.ts'

const key = (name: string, code: string, down: boolean, mods: Modifier[] = []): InputEvent => ({
  kind: 'key',
  key: name,
  code,
  down,
  repeat: false,
  mods
})

/** `held` then `name`, pressed in order and let go in reverse, as the Space is to get it. */
const chord = (held: [string, string, Modifier], name: string, code: string): InputEvent[] => [
  key(held[0], held[1], true, [held[2]]),
  key(name, code, true, [held[2]]),
  key(name, code, false, [held[2]]),
  key(held[0], held[1], false)
]

const CTRL: [string, string, Modifier] = ['Control', 'ControlLeft', 'control']
const ALT: [string, string, Modifier] = ['Alt', 'AltLeft', 'alt']
const COMMAND: [string, string, Modifier] = ['Meta', 'MetaLeft', 'meta']

const listed = (guest: 'linux' | 'windows' | 'macos') => sendKeysFor(guest).map((entry) => [entry.label, entry.events])

test('a Linux or Windows computer gets the Control chords, Alt+Tab, Super and Print Screen', () => {
  const expected = [
    ['Ctrl+W', chord(CTRL, 'w', 'KeyW')],
    ['Ctrl+T', chord(CTRL, 't', 'KeyT')],
    ['Ctrl+N', chord(CTRL, 'n', 'KeyN')],
    ['Ctrl+Q', chord(CTRL, 'q', 'KeyQ')],
    ['Alt+Tab', chord(ALT, 'Tab', 'Tab')],
    ['Super', [key('Meta', 'MetaLeft', true, ['meta']), key('Meta', 'MetaLeft', false)]],
    ['Print Screen', [key('PrintScreen', 'PrintScreen', true), key('PrintScreen', 'PrintScreen', false)]]
  ]
  assert.deepEqual(listed('linux'), expected)
  assert.deepEqual(listed('windows'), expected)
})

test('a Mac gets the Command chords instead', () => {
  assert.deepEqual(listed('macos'), [
    ['Command+W', chord(COMMAND, 'w', 'KeyW')],
    ['Command+T', chord(COMMAND, 't', 'KeyT')],
    ['Command+N', chord(COMMAND, 'n', 'KeyN')],
    ['Command+Q', chord(COMMAND, 'q', 'KeyQ')],
    ['Command+Tab', chord(COMMAND, 'Tab', 'Tab')]
  ])
})

test('no chord leaves anything down', () => {
  for (const guest of ['linux', 'windows', 'macos'] as const) {
    for (const { label, events } of sendKeysFor(guest)) {
      const held = new Set<string>()
      for (const event of events) if (event.kind === 'key') event.down ? held.add(event.code) : held.delete(event.code)
      assert.deepEqual([...held], [], `${guest} ${label}`)
    }
  }
})
