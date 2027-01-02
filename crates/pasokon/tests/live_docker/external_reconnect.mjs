// Drives the dropped media socket check in hand-back mode: a held key stops
// when the socket closes, the page opens a new media socket with a new ticket,
// and typing reaches the computer without a click.

export const MEDIA_SOCKETS_SCRIPT = `
globalThis.__mediaSockets = []
globalThis.WebSocket = class extends WebSocket {
  constructor(...args) {
    super(...args)
    if (String(args[0]).includes('/media?ticket=')) globalThis.__mediaSockets.push(this)
  }
}
`

const HELD_KEY = 'z'
const TYPED_LINE = 'reconnect'
const RECONNECT_MS = 10_000
const LINE_WAIT_MS = 15_000

function keyEvent(type, character) {
  const upper = character.toUpperCase()
  const event = {
    type,
    key: character,
    code: `Key${upper}`,
    windowsVirtualKeyCode: upper.charCodeAt(0)
  }
  if (type === 'keyDown') {
    event.text = character
    event.unmodifiedText = character
  }
  return event
}

function openTestInput() {
  let buffer = ''
  let ended = false
  let closed = false
  const waiting = []
  const deliver = () => {
    while (waiting.length > 0 && (buffer.includes('\n') || ended)) {
      const index = buffer.indexOf('\n')
      const entry = waiting.shift()
      if (index < 0) {
        entry.reject(new Error('the test closed its input'))
        continue
      }
      entry.resolve(buffer.slice(0, index))
      buffer = buffer.slice(index + 1)
    }
  }
  const onData = (chunk) => {
    buffer += chunk
    deliver()
  }
  const onEnd = () => {
    ended = true
    deliver()
  }
  process.stdin.setEncoding('utf8')
  process.stdin.on('data', onData)
  process.stdin.on('end', onEnd)
  return {
    next(expected) {
      return new Promise((resolve, reject) => {
        let timer
        const entry = {
          resolve(value) {
            clearTimeout(timer)
            if (value === expected) resolve(value)
            else reject(new Error(`the test said ${value}, expected ${expected}`))
          },
          reject(error) {
            clearTimeout(timer)
            reject(error)
          }
        }
        timer = setTimeout(() => {
          const index = waiting.indexOf(entry)
          if (index >= 0) waiting.splice(index, 1)
          reject(new Error(`the test did not say ${expected}`))
        }, LINE_WAIT_MS)
        waiting.push(entry)
        deliver()
      })
    },
    close() {
      if (closed) return
      closed = true
      process.stdin.off('data', onData)
      process.stdin.off('end', onEnd)
      process.stdin.pause()
      process.stdin.destroy()
    }
  }
}

const OPEN_MEDIA_SOCKETS = `(globalThis.__mediaSockets ?? []).filter(
  (socket) => socket.readyState === WebSocket.OPEN && socket.url.includes('/media?ticket=')
)`

export async function runReconnectCheck({ send, evaluate, until }) {
  const input = openTestInput()
  try {
    const firstAddress = await evaluate(`(() => {
      const socket = ${OPEN_MEDIA_SOCKETS}.at(-1)
      if (!socket) throw new Error('the viewer has no open media socket')
      const focused = document.activeElement
      if (!focused || focused === document.body) throw new Error('the viewer has no focus')
      globalThis.__reconnectFocus = focused
      return socket.url
    })()`)
    const firstTicket = new URL(firstAddress).searchParams.get('ticket')
    if (!firstTicket) throw new Error('the media socket has no ticket')

    await send('Input.dispatchKeyEvent', keyEvent('keyDown', HELD_KEY))
    process.stdout.write('HELD\n')
    await input.next('close')
    await evaluate(`(() => {
      const socket = ${OPEN_MEDIA_SOCKETS}.at(-1)
      if (!socket) throw new Error('there is no open media socket to close')
      socket.close()
      return true
    })()`)
    process.stdout.write('CLOSED\n')

    const reconnected = await until(
      'the media socket to reconnect',
      async () => {
        const state = await evaluate(`(() => {
          const socket = ${OPEN_MEDIA_SOCKETS}.at(-1)
          if (!socket) return null
          return {
            url: socket.url,
            streaming: document.querySelector('.cua-dot')?.dataset.state === 'streaming',
            focus: document.activeElement === globalThis.__reconnectFocus
          }
        })()`)
        return state && state.streaming ? state : null
      },
      RECONNECT_MS
    )
    if (new URL(reconnected.url).searchParams.get('ticket') === firstTicket) {
      throw new Error('the new media socket kept the old ticket')
    }
    if (!reconnected.focus) throw new Error('the picture came back without the focus')

    await input.next('release')
    await send('Input.dispatchKeyEvent', keyEvent('keyUp', HELD_KEY))
    for (const character of TYPED_LINE) {
      await send('Input.dispatchKeyEvent', keyEvent('keyDown', character))
      await send('Input.dispatchKeyEvent', keyEvent('keyUp', character))
    }
    process.stdout.write('TYPED\n')
  } finally {
    input.close()
  }
}
