// Starts a headless Chrome on its own temporary profile and talks to it over the DevTools protocol.

import { spawn } from 'node:child_process'
import { mkdtemp, readFile, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'

const CHROME = '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome'

/** The DevTools protocol over one socket, with a session for each page. */
async function connect(url) {
  const socket = new WebSocket(url)
  await new Promise((ready, failed) => {
    socket.onopen = ready
    socket.onerror = () => failed(new Error('Chrome did not accept the connection.'))
  })
  let next = 0
  const waiting = new Map()
  const listeners = new Map()
  socket.onmessage = ({ data }) => {
    const message = JSON.parse(data)
    if (!message.id) return void listeners.get(message.sessionId)?.(message.method, message.params)
    const found = waiting.get(message.id)
    if (!found) return
    waiting.delete(message.id)
    clearTimeout(found.timer)
    if (message.error) found.failed(new Error(`${found.method}: ${message.error.message}`))
    else found.ready(message.result)
  }
  socket.onclose = () => {
    for (const { timer, failed } of waiting.values()) {
      clearTimeout(timer)
      failed(new Error('Chrome closed.'))
    }
    waiting.clear()
  }
  return {
    listeners,
    send(method, params = {}, sessionId) {
      return new Promise((ready, failed) => {
        // A closed socket drops what is sent without a word, and the answer would be waited for.
        if (socket.readyState !== WebSocket.OPEN) return failed(new Error('Chrome closed.'))
        const id = ++next
        const timer = setTimeout(() => {
          waiting.delete(id)
          failed(new Error(`${method} was not answered in 15 s.`))
        }, 15_000)
        waiting.set(id, { method, ready, failed, timer })
        socket.send(JSON.stringify({ id, method, params, sessionId }))
      })
    },
    close: () => socket.close()
  }
}

async function debuggerUrl(profile, chrome) {
  for (let tries = 0; tries < 200; tries++) {
    if (chrome.exitCode !== null) throw new Error('Chrome exited before it was ready.')
    const [port, path] = (await readFile(join(profile, 'DevToolsActivePort'), 'utf8').catch(() => '')).split('\n')
    if (port && path) return `ws://127.0.0.1:${port}${path}`
    await sleep(50)
  }
  throw new Error('Chrome did not start.')
}

/** `close` stops that Chrome and removes its profile. */
export async function startChrome() {
  const profile = await mkdtemp(join(tmpdir(), 'pasokon-preview-'))
  const chrome = spawn(
    CHROME,
    [
      '--headless=new',
      '--remote-debugging-port=0',
      `--user-data-dir=${profile}`,
      '--use-mock-keychain',
      '--no-first-run',
      '--no-default-browser-check',
      '--disable-background-networking',
      '--disable-component-update',
      '--disable-default-apps',
      '--disable-extensions',
      '--disable-sync',
      // Three pages run at once, and none of them may be slowed as if it were hidden.
      '--disable-background-timer-throttling',
      '--disable-backgrounding-occluded-windows',
      '--disable-renderer-backgrounding',
      'about:blank'
    ],
    { stdio: 'ignore' }
  )
  const exited = new Promise((done) => {
    chrome.once('exit', done)
    chrome.once('error', done)
  })
  let browser

  async function close() {
    browser?.close()
    if (chrome.pid && chrome.exitCode === null && chrome.signalCode === null) {
      chrome.kill('SIGTERM')
      const last = setTimeout(() => chrome.kill('SIGKILL'), 5000)
      await exited
      clearTimeout(last)
    }
    await rm(profile, { recursive: true, force: true, maxRetries: 20, retryDelay: 100 })
  }

  try {
    browser = await connect(await debuggerUrl(profile, chrome))
  } catch (error) {
    await close()
    throw error
  }
  return { browser, close, pid: chrome.pid, profile }
}
