// Starts what the pages need: Chrome and the file server.

import { startChrome } from './chrome.mjs'
import { openPage } from './page.mjs'
import { serve } from './server.mjs'

/** Starts Chrome and the file server. `open` gives a page; `close` leaves nothing behind. */
export async function launch() {
  const server = await serve()
  const origin = `http://127.0.0.1:${server.address().port}`
  const stopServing = () => {
    server.closeAllConnections()
    server.close()
  }
  let chrome
  try {
    chrome = await startChrome()
  } catch (error) {
    stopServing()
    throw error
  }
  return {
    open: (options) => openPage(chrome.browser, origin, options),
    async close() {
      await chrome.close()
      stopServing()
    },
    pid: chrome.pid,
    profile: chrome.profile
  }
}
