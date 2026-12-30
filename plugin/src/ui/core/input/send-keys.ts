// The chords this computer or Orca would take for itself, offered as a menu (ui-plan section 5). They
// are ready-made events: nothing is translated on the way, so Super stays Super.

import type { InputEvent, Modifier, Space } from '../../../protocol.ts'
import { keyEvent } from './keys.ts'

type Part = [key: string, code: string, modifier?: Modifier]
export type SendKey = { label: string; events: InputEvent[] }

/** A shortcut as a person types it: pressed in order, released in reverse. */
function stroke(...parts: Part[]): InputEvent[] {
  const mods: Modifier[] = []
  const downs = parts.map(([key, code, modifier]) => {
    if (modifier) mods.push(modifier)
    return keyEvent({ key, code }, true, [...mods])
  })
  const ups = [...parts].reverse().map(([key, code, modifier]) => {
    if (modifier) mods.splice(mods.indexOf(modifier), 1)
    return keyEvent({ key, code }, false, [...mods])
  })
  return [...downs, ...ups]
}

const CTRL: Part = ['Control', 'ControlLeft', 'control']
const ALT: Part = ['Alt', 'AltLeft', 'alt']
const COMMAND: Part = ['Meta', 'MetaLeft', 'meta']
const TAB: Part = ['Tab', 'Tab']

const LETTERS = ['W', 'T', 'N', 'Q']
const letter = (name: string): Part => [name.toLowerCase(), `Key${name}`]

const SEND_KEYS: readonly SendKey[] = [
  ...LETTERS.map((name) => ({ label: `Ctrl+${name}`, events: stroke(CTRL, letter(name)) })),
  { label: 'Alt+Tab', events: stroke(ALT, TAB) },
  { label: 'Super', events: stroke(COMMAND) },
  { label: 'Print Screen', events: stroke(['PrintScreen', 'PrintScreen']) }
]

const MAC_SEND_KEYS: readonly SendKey[] = [
  ...LETTERS.map((name) => ({ label: `Command+${name}`, events: stroke(COMMAND, letter(name)) })),
  { label: 'Command+Tab', events: stroke(COMMAND, TAB) }
]

export const sendKeysFor = (guest: Space['guest']): readonly SendKey[] => (guest === 'macos' ? MAC_SEND_KEYS : SEND_KEYS)
