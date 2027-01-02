// Reloads the closed page when the session ends, and shows it when the service is gone.
const CLOSED = 'This viewer is closed. Open it again from Orca.'

// Opacity, not visibility: a hidden element loses the focus, and typing with it.
function show(visible) {
  const app = document.getElementById('app')
  if (!app) return
  app.style.opacity = visible ? '' : '0'
}

let closes = 0

function showClosed() {
  const message = document.createElement('p')
  message.textContent = CLOSED
  document.body.replaceChildren(message)
  history.replaceState(null, '', location.pathname)
}

const pause = () => new Promise((resolve) => setTimeout(resolve, 1000))

async function ask() {
  const before = closes
  try {
    const response = await fetch('../watch', { cache: 'no-store' })
    if (response.status === 204) {
      // An answer asked for before the last close says nothing about now.
      if (before === closes) show(true)
      return 'live'
    }
    location.replace(location.pathname)
    return 'ended'
  } catch {
    return 'failed'
  }
}

// Asks once a second and never leaves a request open: a browser keeps only six
// connections to the service for all viewer tabs together.
async function watch() {
  let failures = 0
  while (failures < 2) {
    await pause()
    const state = await ask()
    if (state === 'ended') return
    if (state === 'live') {
      failures = 0
    } else {
      failures += 1
    }
  }
  showClosed()
}

// Cua's viewer uses the global WebSocket, so its socket closing hides the last
// picture until the next watch answer is 204.
globalThis.WebSocket = class extends WebSocket {
  constructor(...args) {
    super(...args)
    this.addEventListener('close', () => {
      closes += 1
      show(false)
      void ask()
    })
  }

  // Cua closes a session's input with its socket, so a page that attaches to
  // the same session again can only watch. 4401 makes Cua open a new one.
  get onclose() {
    return super.onclose
  }

  set onclose(handler) {
    if (typeof handler !== 'function') {
      super.onclose = handler
      return
    }
    super.onclose = function (event) {
      const code = [1000, 4400, 4401, 4404, 4410, 4429, 4500].includes(event?.code)
        ? event.code
        : 4401
      handler.call(this, { code })
    }
  }
}

watch()
