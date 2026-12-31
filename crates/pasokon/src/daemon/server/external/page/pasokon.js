// Reloads the closed page when the session ends, and shows it when the service is gone.
const CLOSED = 'This viewer is closed. Open it again from Orca.'

function showClosed() {
  const message = document.createElement('p')
  message.textContent = CLOSED
  document.body.replaceChildren(message)
}

async function watch() {
  let failures = 0
  for (;;) {
    try {
      const response = await fetch('../watch', { cache: 'no-store' })
      if (response.status === 204) {
        failures = 0
        continue
      }
      location.replace(location.pathname)
      return
    } catch {
      failures += 1
      if (failures > 1) {
        showClosed()
        return
      }
      await new Promise((resolve) => setTimeout(resolve, 1000))
    }
  }
}

watch()
