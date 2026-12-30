// What a key pressed on this computer becomes on the Space (ui-plan section 5, Keys).

import type { InputEvent, Modifier, Space } from '../../../protocol.ts'

type Flags = { shiftKey: boolean; ctrlKey: boolean; altKey: boolean; metaKey: boolean }
export type KeyPress = Flags & { key: string; code: string; repeat: boolean }
type Sent = { key: string; code: string }
type Part = [key: string, code: string, modifier?: Modifier]

const MODIFIER_CODE = /^(Shift|Control|Alt|Meta)(Left|Right)$/
const COMMAND_CODE = /^Meta(Left|Right)$/
const LEAVE_CODE = /^(Control|Alt)(Left|Right)$/

const isModifier = (code: string, key: string) => MODIFIER_CODE.test(code) || key === 'AltGraph'

const keyEvent = ({ key, code }: Sent, down: boolean, mods: Modifier[], repeat = false): InputEvent => ({
  kind: 'key',
  key,
  code,
  down,
  repeat,
  mods
})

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

/** The keys this computer or Orca would take for itself, offered as a menu. */
export const SEND_KEYS: readonly { label: string; events: InputEvent[] }[] = [
  { label: 'Ctrl+W', events: stroke(CTRL, ['w', 'KeyW']) },
  { label: 'Ctrl+T', events: stroke(CTRL, ['t', 'KeyT']) },
  { label: 'Ctrl+N', events: stroke(CTRL, ['n', 'KeyN']) },
  { label: 'Ctrl+Q', events: stroke(CTRL, ['q', 'KeyQ']) },
  { label: 'Alt+Tab', events: stroke(['Alt', 'AltLeft', 'alt'], ['Tab', 'Tab']) },
  { label: 'Super', events: stroke(['Meta', 'MetaLeft', 'meta']) },
  { label: 'Print Screen', events: stroke(['PrintScreen', 'PrintScreen']) }
]

export function createKeys(guest: Space['guest']) {
  /** What is down, by physical code, with what its release must send. */
  const sent = new Map<string, Sent>()
  /** Every physical code pressed since nothing was last down. */
  const chord = new Set<string>()
  /** Codes whose press was taken here and not let go. A repeat of any other is not for the Space. */
  const pressed = new Set<string>()

  /** Left Command is Control unless the guest is a Mac, and so is the right one while the left is down. */
  function translate({ key, code }: KeyPress): Sent {
    if (guest !== 'macos') {
      if (code === 'MetaLeft') return { key: 'Control', code: 'ControlLeft' }
      if (code === 'MetaRight' && sent.has('MetaLeft')) return { key: 'Control', code: 'ControlRight' }
    }
    return { key, code }
  }

  /** What a held Command stands for, going by what was sent for it. */
  function commandModifier(): Modifier {
    if (guest === 'macos') return 'meta'
    return !sent.has('MetaLeft') && sent.get('MetaRight')?.key === 'Meta' ? 'meta' : 'control'
  }

  /** The modifiers of a key or pointer event, as the Space should see them. */
  function mods(flags: Flags): Modifier[] {
    const list: Modifier[] = []
    if (flags.shiftKey) list.push('shift')
    if (flags.ctrlKey) list.push('control')
    if (flags.altKey) list.push('alt')
    const command = flags.metaKey ? commandModifier() : null
    if (command && !list.includes(command)) list.push(command)
    return list
  }

  /** True when what was just let go was Control and Option and nothing else. */
  function wasLeaveChord(): boolean {
    const codes = [...chord]
    return (
      codes.every((code) => LEAVE_CODE.test(code)) &&
      ['Control', 'Alt'].every((name) => codes.some((code) => code.startsWith(name)))
    )
  }

  /**
   * macOS host behaviour: Caps Lock gives a keydown when it goes on and a keyup only when it goes off.
   * Each is one press on the Space, and it is never held or part of the chord.
   */
  const capsPress = (event: KeyPress) => [keyEvent(event, true, mods(event)), keyEvent(event, false, mods(event))]

  return {
    mods,

    down(event: KeyPress): InputEvent[] {
      // Its press came before control did, as when Enter is held on the Take Control button.
      if (event.repeat && !pressed.has(event.code)) return []
      pressed.add(event.code)
      if (event.code === 'CapsLock') return event.repeat ? [] : capsPress(event)
      if (sent.size === 0) chord.clear()
      chord.add(event.code)
      const modifier = isModifier(event.code, event.key)
      const held = sent.get(event.code)
      // A held modifier stays what it was first sent as. Other keys send what they type now.
      const as = modifier ? (held ?? translate(event)) : { key: event.key, code: event.code }
      // macOS gives no keyup for a key pressed while Command is down, so each press is a whole tap.
      if (!modifier && event.metaKey) {
        sent.delete(event.code)
        return [keyEvent(as, true, mods(event), event.repeat), keyEvent(as, false, mods(event))]
      }
      if (!held) sent.set(event.code, as)
      return [keyEvent(as, true, mods(event), event.repeat)]
    },

    up(event: KeyPress): { events: InputEvent[]; leave: boolean } {
      pressed.delete(event.code)
      if (event.code === 'CapsLock') return { events: capsPress(event), leave: false }
      const was = sent.get(event.code)
      if (!was) return { events: [], leave: false }
      sent.delete(event.code)
      const events: InputEvent[] = []
      if (COMMAND_CODE.test(event.code)) {
        // The keyup of anything pressed before Command may have been swallowed too.
        for (const [code, other] of sent) {
          if (isModifier(code, other.key)) continue
          sent.delete(code)
          events.push(keyEvent(other, false, mods(event)))
        }
      }
      events.push(keyEvent(was, false, mods(event)))
      return { events, leave: sent.size === 0 && wasLeaveChord() }
    },

    /** For blur and hand back. The input queue lets go of what the Space holds. */
    reset(): void {
      sent.clear()
      chord.clear()
      pressed.clear()
    }
  }
}
