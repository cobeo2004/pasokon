// Opens one external viewer page in headless Chrome. In hand-back mode it waits
// for streaming and the initial controls, then after the Rust test hands back
// waits for the closed page. In failed-fetch mode it opens a page served by the
// Rust test and waits for the closed sentence after that server stops.

import { existsSync } from 'node:fs'
import { setTimeout as sleep } from 'node:timers/promises'
import { until } from '../../../../plugin/test-fixture/checks/harness.mjs'
import { startChrome } from '../../../../plugin/test-fixture/preview/chrome.mjs'
import { MEDIA_SOCKETS_SCRIPT, runReconnectCheck } from './external_reconnect.mjs'

const CHROME = '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome'
const CLOSED = 'This viewer is closed. Open it again from Orca.'
const url = process.argv[2]
const mode = process.argv[3] ?? 'hand-back'

if (!existsSync(CHROME)) {
  console.log('SKIP no Chrome here; skipping the Chrome external viewer page check')
  process.exit(0)
}

const chrome = await startChrome()
let targetId = null
try {
  const created = await chrome.browser.send('Target.createTarget', { url: 'about:blank', newWindow: true })
  targetId = created.targetId
  const attached = await chrome.browser.send('Target.attachToTarget', { targetId, flatten: true })
  const sessionId = attached.sessionId
  const send = (method, params = {}) => chrome.browser.send(method, params, sessionId)
  const errors = []
  chrome.browser.listeners.set(sessionId, (method, params) => {
    if (method === 'Runtime.exceptionThrown') {
      errors.push(params.exceptionDetails.exception?.description ?? params.exceptionDetails.text)
    } else if (method === 'Runtime.consoleAPICalled' && params.type === 'error') {
      errors.push(params.args.map((arg) => arg.value ?? arg.description).join(' '))
    } else if (method === 'Log.entryAdded' && params.entry.level === 'error') {
      errors.push(params.entry.text)
    }
  })
  const evaluate = async (expression) => {
    const { result, exceptionDetails } = await send('Runtime.evaluate', {
      expression,
      awaitPromise: true,
      returnByValue: true
    })
    if (exceptionDetails) throw new Error(exceptionDetails.exception?.description ?? exceptionDetails.text)
    return result.value
  }
  await send('Runtime.enable')
  await send('Page.enable')
  await send('Log.enable')
  if (mode === 'hand-back') {
    await send('Page.addScriptToEvaluateOnNewDocument', { source: MEDIA_SOCKETS_SCRIPT })
  }
  await send('Page.navigate', { url })
  if (mode === 'hand-back') {
    await until(
      'the external viewer to stream',
      () => evaluate(`document.querySelector('.cua-dot')?.dataset.state === 'streaming'`),
      15000
    )
    const controls = await evaluate(`(() => {
      const visible = (node) => {
        if (!node || node.hidden) return false
        const style = getComputedStyle(node)
        if (style.display === 'none' || style.visibility === 'hidden' || style.opacity === '0') return false
        return node.getClientRects().length > 0
      }
      const clipboard = document.querySelector('button[data-id="clipboard"]')
      const sound = document.querySelector('button[data-id="audio"]')
      return {
        clipboardPresent: !!clipboard,
        clipboardVisible: visible(clipboard),
        soundLabel: sound ? (sound.getAttribute('aria-label') ?? sound.getAttribute('title') ?? '') : ''
      }
    })()`)
    if (!controls.clipboardPresent) throw new Error('the clipboard button is missing')
    if (controls.clipboardVisible) throw new Error('the clipboard button is visible')
    if (controls.soundLabel !== 'Sound off') throw new Error('the sound button is not Sound off')
    await evaluate(`(async () => {
      const app = document.getElementById('app')
      if (!app) throw new Error('the viewer has no app')
      const focused = document.activeElement
      if (!focused || focused === document.body) throw new Error('the viewer has no focus')
      const seen = []
      const observer = new MutationObserver(() => {
        seen.push(app.style.opacity)
      })
      observer.observe(app, { attributes: true, attributeFilter: ['style'] })
      const target = new URL('../media?ticket=none', location.href)
      target.protocol = 'ws:'
      const socket = new WebSocket(target.href)
      try {
        const deadline = Date.now() + 3000
        while (Date.now() < deadline) {
          const hidden = seen.indexOf('0')
          if (hidden >= 0 && seen.slice(hidden + 1).includes('')) {
            if (document.activeElement !== focused) throw new Error('the picture came back without the focus')
            return
          }
          await new Promise((resolve) => setTimeout(resolve, 25))
        }
        throw new Error('the picture did not hide and come back: ' + JSON.stringify(seen))
      } finally {
        observer.disconnect()
        socket.close()
      }
    })()`)
    const stillStreaming = await evaluate(
      `document.querySelector('.cua-dot')?.dataset.state === 'streaming'`
    )
    if (!stillStreaming) throw new Error('the stream stopped after the picture came back')
    await runReconnectCheck({ send, evaluate, until })
    process.stdout.write('STREAMING\n')
    await until(
      'the closed viewer',
      async () => {
        const state = await evaluate(`(() => ({
          text: document.body?.innerText.trim() ?? '',
          canvases: document.querySelectorAll('canvas').length,
          videos: document.querySelectorAll('video').length,
          hash: location.hash
        }))()`)
        return (
          state.text === CLOSED &&
          state.canvases === 0 &&
          state.videos === 0 &&
          state.hash === ''
        )
      },
      3000
    )
    await sleep(200)
    const csp = errors.filter((line) => /content security policy|refused to .*because/i.test(line))
    if (csp.length > 0) {
      console.error(csp.join('\n'))
      process.exitCode = 1
    }
  } else {
    await until(
      'the viewer page to load',
      () => evaluate(`document.readyState === 'complete' && !!document.body`),
      10000
    )
    process.stdout.write('OPEN\n')
    await until(
      'the closed sentence',
      async () => {
        const text = await evaluate(`document.body?.innerText.trim() ?? ''`)
        return text === CLOSED
      },
      5000
    )
  }
} catch (error) {
  console.error(String(error?.stack ?? error))
  process.exitCode = 1
} finally {
  if (targetId) await chrome.browser.send('Target.closeTarget', { targetId }).catch(() => {})
  chrome.browser.listeners.clear()
  await chrome.close()
}
