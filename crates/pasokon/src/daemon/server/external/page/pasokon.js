// Reloads the closed page when the session ends, and shows it when the service is gone.
const CLOSED = 'This viewer is closed. Open it again from Orca.'

function showClosed() {
  const message = document.createElement('p')
  message.textContent = CLOSED
  document.body.replaceChildren(message)
  history.replaceState(null, '', location.pathname)
}

const pause = () => new Promise((resolve) => setTimeout(resolve, 1000))

// Asks once a second and never leaves a request open: a browser keeps only six
// connections to the service for all viewer tabs together.
async function watch() {
  let failures = 0
  while (failures < 2) {
    await pause()
    try {
      const response = await fetch('../watch', { cache: 'no-store' })
      if (response.status !== 204) {
        location.replace(location.pathname)
        return
      }
      failures = 0
    } catch {
      failures += 1
    }
  }
  showClosed()
}

watch()
