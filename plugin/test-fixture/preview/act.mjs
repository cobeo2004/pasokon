// The act steps: what a test or a shot does to a page, in page pixels.

import { setTimeout as sleep } from 'node:timers/promises'

const MODIFIERS = { Alt: 1, Control: 2, Meta: 4, Shift: 8 }
const KEYS = {
  Enter: ['Enter', 13, '\r'],
  Escape: ['Escape', 27],
  Tab: ['Tab', 9],
  Backspace: ['Backspace', 8],
  ArrowLeft: ['ArrowLeft', 37],
  ArrowUp: ['ArrowUp', 38],
  ArrowRight: ['ArrowRight', 39],
  ArrowDown: ['ArrowDown', 40],
  Home: ['Home', 36],
  End: ['End', 35],
  Control: ['ControlLeft', 17],
  Alt: ['AltLeft', 18],
  Meta: ['MetaLeft', 91],
  Shift: ['ShiftLeft', 16],
  ' ': ['Space', 32, ' '],
  '-': ['Minus', 189, '-'],
  '=': ['Equal', 187, '='],
  '.': ['Period', 190, '.'],
  ',': ['Comma', 188, ','],
  '/': ['Slash', 191, '/'],
  ';': ['Semicolon', 186, ';']
}

function describeKey(key) {
  const named = KEYS[key]
  if (named) {
    const [code, windowsVirtualKeyCode, text] = named
    return { key, code, windowsVirtualKeyCode, text }
  }
  const upper = key.toUpperCase()
  if (/^[A-Z]$/.test(upper)) return { key, code: `Key${upper}`, windowsVirtualKeyCode: upper.charCodeAt(0), text: key }
  if (/^\d$/.test(key)) return { key, code: `Digit${key}`, windowsVirtualKeyCode: key.charCodeAt(0), text: key }
  return { key, code: '', windowsVirtualKeyCode: 0, text: key }
}

export function actSteps({ send, evaluate, worker, held, answer }) {
  const mouse = (type, [x, y], more) => send('Input.dispatchMouseEvent', { type, x, y, ...more })

  async function point(target) {
    if (Array.isArray(target)) return target
    const found = await evaluate(`(() => {
      const node = [...document.querySelectorAll(${JSON.stringify(target)})].find((n) => n.getClientRects().length)
      if (!node) return null
      node.scrollIntoView({ block: 'nearest' })
      const box = node.getBoundingClientRect()
      return [box.x + box.width / 2, box.y + box.height / 2]
    })()`)
    if (!found) throw new Error(`Nothing on show matches ${target}.`)
    return found
  }

  function keyEvent(type, name, modifiers, autoRepeat = false) {
    const { text, ...key } = describeKey(name)
    // With Control, Command or Option held a key types nothing.
    const types = text && !(modifiers & (MODIFIERS.Alt | MODIFIERS.Control | MODIFIERS.Meta))
    const down = type === 'keyDown'
    return send('Input.dispatchKeyEvent', {
      ...key,
      modifiers,
      autoRepeat,
      type: down ? (types ? 'keyDown' : 'rawKeyDown') : 'keyUp',
      ...(down && types ? { text, unmodifiedText: text } : {})
    })
  }

  /** Presses the keys of `Control+Alt` in order, then lets them go in reverse. */
  async function press(combination) {
    const names = combination === '+' ? ['+'] : combination.split('+')
    let modifiers = 0
    for (const name of names) await keyEvent('keyDown', name, (modifiers |= MODIFIERS[name] ?? 0))
    for (const name of names.reverse()) await keyEvent('keyUp', name, (modifiers &= ~(MODIFIERS[name] ?? 0)))
  }

  const steps = {
    async click(target) {
      const at = await point(target)
      await mouse('mouseMoved', at)
      await mouse('mousePressed', at, { button: 'left', buttons: 1, clickCount: 1 })
      await mouse('mouseReleased', at, { button: 'left', buttons: 0, clickCount: 1 })
    },
    /** The second click of a double-click, as Chrome counts it. */
    async clickagain(target) {
      const at = await point(target)
      await mouse('mousePressed', at, { button: 'left', buttons: 1, clickCount: 2 })
      await mouse('mouseReleased', at, { button: 'left', buttons: 0, clickCount: 2 })
    },
    async rightclick(target) {
      const at = await point(target)
      await mouse('mouseMoved', at)
      await mouse('mousePressed', at, { button: 'right', buttons: 2, clickCount: 1 })
      await mouse('mouseReleased', at, { button: 'right', buttons: 0, clickCount: 1 })
    },
    hover: async (target) => mouse('mouseMoved', await point(target)),
    async mousedown(target) {
      const at = await point(target)
      await mouse('mouseMoved', at)
      await mouse('mousePressed', at, { button: 'left', buttons: 1, clickCount: 1 })
    },
    mouseup: async (target) => mouse('mouseReleased', await point(target), { button: 'left', buttons: 0, clickCount: 1 }),
    async drag([x1, y1, x2, y2]) {
      await mouse('mouseMoved', [x1, y1])
      await mouse('mousePressed', [x1, y1], { button: 'left', buttons: 1, clickCount: 1 })
      for (let i = 1; i <= 8; i++) {
        await mouse('mouseMoved', [x1 + ((x2 - x1) * i) / 8, y1 + ((y2 - y1) * i) / 8], { button: 'left', buttons: 1 })
        await sleep(20)
      }
      await mouse('mouseReleased', [x2, y2], { button: 'left', buttons: 0, clickCount: 1 })
    },
    async type(text) {
      for (const character of text) {
        const modifiers = /^[A-Z]$/.test(character) ? MODIFIERS.Shift : 0
        await keyEvent('keyDown', character, modifiers)
        await keyEvent('keyUp', character, modifiers)
      }
    },
    key: press,
    down: (name) => keyEvent('keyDown', name, MODIFIERS[name] ?? 0),
    up: (name) => keyEvent('keyUp', name, 0),
    /** What a key held down sends again. */
    repeat: (name) => keyEvent('keyDown', name, MODIFIERS[name] ?? 0, true),
    wheel: ([x, y, deltaX, deltaY]) => mouse('mouseWheel', [x, y], { deltaX, deltaY }),
    wait: (ms) => sleep(ms),
    /** Holds every animation and transition at this many ms, so that a still can show it part way. */
    freeze: (ms) => evaluate(`for (const moving of document.getAnimations()) { moving.pause(); moving.currentTime = ${Number(ms)} }`),
    /** The frame's size changes under the page. */
    resize: ([width, height]) => send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false }),
    /** The tab's file changes under it. */
    file: (text) => evaluate(`window.__pk.file(${JSON.stringify(text)})`),
    async fixture({ name, input }) {
      // What a test asks by hand goes with the key, as a page's would.
      const answered = await worker.request(name, name.startsWith('fixture.') ? input : worker.withKey(input))
      if (answered && answered.ok === false) throw new Error(`${name}: ${answered.error.message}`)
    },
    hold: async (name) => void held.set(name, held.get(name) ?? []),
    async release(name) {
      const kept = held.get(name) ?? []
      held.delete(name)
      for (const message of kept) await answer(message)
    }
  }

  return steps
}
