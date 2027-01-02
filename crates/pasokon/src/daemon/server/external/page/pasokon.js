// Reloads the closed page when the session ends, and shows it when the service is gone.
const CLOSED = 'This viewer is closed. Open it again from Orca.'

function show(visible) {
  const app = document.getElementById('app')
  if (!app) return
  app.style.visibility = visible ? '' : 'hidden'
}

function showClosed() {
  const message = document.createElement('p')
  message.textContent = CLOSED
  document.body.replaceChildren(message)
  history.replaceState(null, '', location.pathname)
}

const pause = () => new Promise((resolve) => setTimeout(resolve, 1000))

async function ask() {
  try {
    const response = await fetch('../watch', { cache: 'no-store' })
    if (response.status === 204) {
      show(true)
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
      show(false)
      void ask()
    })
  }
}

watch()
