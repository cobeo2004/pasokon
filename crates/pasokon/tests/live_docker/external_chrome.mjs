// Opens one external viewer page in headless Chrome, waits for streaming, and
// reports when it has stopped. The Rust test performs the hand back.

import { existsSync } from 'node:fs'
import { setTimeout as sleep } from 'node:timers/promises'
import { until } from '../../../../plugin/test-fixture/checks/harness.mjs'
import { startChrome } from '../../../../plugin/test-fixture/preview/chrome.mjs'

const CHROME = '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome'
const url = process.argv[2]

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
      errors.push(`${params.entry.text} ${params.entry.url ?? ''}`.trim())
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
  await send('Page.navigate', { url })
  await until(
    'the external viewer to stream',
    () => evaluate(`document.querySelector('.cua-dot')?.dataset.state === 'streaming'`),
    15000
  )
  process.stdout.write('STREAMING\n')
  await until(
    'the external viewer to stop streaming',
    async () => {
      const state = await evaluate(`document.querySelector('.cua-dot')?.dataset.state ?? ''`)
      return state !== '' && state !== 'streaming'
    },
    15000
  )
  await sleep(200)
  const csp = errors.filter((line) => /content security policy|refused to .*because/i.test(line))
  if (csp.length > 0) {
    console.error(csp.join('\n'))
    process.exitCode = 1
  }
} catch (error) {
  console.error(String(error?.stack ?? error))
  process.exitCode = 1
} finally {
  if (targetId) await chrome.browser.send('Target.closeTarget', { targetId }).catch(() => {})
  chrome.browser.listeners.clear()
  await chrome.close()
}
