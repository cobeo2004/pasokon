// One fixture page with its worker, and what can be asked of it.

import { mkdir, writeFile } from 'node:fs/promises'
import { dirname, resolve } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { actSteps } from './act.mjs'
import { standIn, startWorker } from './stand-in.mjs'

export async function openPage(browser, origin, {
  page = 'panel',
  scenario = 'agent-working',
  theme = 'light',
  width = page === 'tab' ? 1280 : 280,
  height,
  file = '{"version":1,"spaceId":"app"}',
  /** As the system setting that asks pages to keep still. */
  reducedMotion = false,
  /** Requests whose answers are kept back from the start, until a `release` step. */
  hold = [],
  /** A page that is open already: this one shares its worker, and so its Snapshot and its store. */
  beside
} = {}) {
  if (page !== 'panel' && page !== 'tab') throw new Error(`There is no page ${page}.`)
  const { targetId } = await browser.send('Target.createTarget', { url: 'about:blank', newWindow: true })
  const { sessionId } = await browser.send('Target.attachToTarget', { targetId, flatten: true })
  const send = (method, params) => browser.send(method, params, sessionId)
  const errors = []
  const orcaCalls = []
  let threw = false

  async function evaluate(expression) {
    const { result, exceptionDetails } = await send('Runtime.evaluate', {
      expression,
      awaitPromise: true,
      returnByValue: true
    })
    if (exceptionDetails) throw new Error(exceptionDetails.exception?.description ?? exceptionDetails.text)
    return result.value
  }
  const deliver = (name, ...args) => {
    const list = args.map((value) => JSON.stringify(value) ?? 'undefined').join(',')
    evaluate(`window.__pk?.${name}(${list})`).catch((error) => errors.push(String(error)))
  }

  let closed = false
  const post = (event, payload) => !closed && deliver('post', event, payload)
  const worker = beside ? beside.worker.join(page, post) : startWorker(page, post)
  const set = beside ? { ok: true } : await worker.request('fixture.set', { name: scenario })
  if (!set.ok) throw new Error(set.error.message)

  /** Requests whose answer is being kept back, by name. */
  const held = new Map(hold.map((name) => [name, []]))
  async function answer({ id, name, input, secret, key, value: kept }) {
    if (held.has(name)) return void held.get(name).push({ id, name, input })
    try {
      const value = secret ? await worker.secrets(secret, key, kept) : await worker.request(name, input)
      if (!closed) deliver('reply', id, true, value)
    } catch ({ code = 'action_failed', message, retryAfterMs }) {
      if (!closed) deliver('reply', id, false, { code, message, retryAfterMs })
    }
  }

  browser.listeners.set(sessionId, (method, params) => {
    if (method === 'Runtime.bindingCalled') {
      const message = JSON.parse(params.payload)
      if (message.note) orcaCalls.push(message)
      else void answer(message)
    } else if (method === 'Runtime.exceptionThrown') {
      threw = true
      errors.push(params.exceptionDetails.exception?.description ?? params.exceptionDetails.text)
    } else if (method === 'Runtime.consoleAPICalled' && params.type === 'error') {
      errors.push(params.args.map((arg) => arg.value ?? arg.description).join(' '))
    } else if (method === 'Log.entryAdded' && params.entry.level === 'error') {
      errors.push(`${params.entry.text} ${params.entry.url ?? ''}`.trim())
    }
  })

  async function waitFor(expression, { ms = 5000, what = expression } = {}) {
    const until = Date.now() + ms
    for (;;) {
      if (await evaluate(expression)) return
      if (Date.now() > until) throw new Error(`Gave up after ${ms} ms waiting for ${what}.\n${errors.join('\n')}`)
      await sleep(30)
    }
  }

  const steps = actSteps({ send, evaluate, worker, held, answer })

  const size = { width, height: height ?? (page === 'tab' ? 800 : 720) }
  await send('Runtime.enable')
  await send('Page.enable')
  await send('Log.enable')
  await send('Runtime.addBinding', { name: 'pkBridge' })
  await send('Emulation.setFocusEmulationEnabled', { enabled: true })
  if (reducedMotion) await send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value: 'reduce' }] })
  await send('Emulation.setDeviceMetricsOverride', { ...size, deviceScaleFactor: 1, mobile: false })
  await send('Page.addScriptToEvaluateOnNewDocument', { source: `(${standIn})(${JSON.stringify(file)})` })
  await send('Page.navigate', { url: `${origin}/test-fixture/pages/${page}.html?theme=${theme}` })
  await waitFor(`document.querySelector('.fx-head') !== null`, { what: 'the page to start' })

  return {
    errors,
    worker,
    /** What the page asked Orca itself to do: `openExternal`, `saveAs`. */
    orcaCalls,
    get threw() {
      return threw
    },
    evaluate,
    waitFor,
    /** Runs one act step, then gives the page a moment to answer it. */
    async act(step) {
      const [[name, value]] = Object.entries(step)
      if (!Object.hasOwn(steps, name)) throw new Error(`There is no act step ${name}.`)
      await steps[name](value)
      await sleep(60)
    },
    calls: () => worker.request('fixture.calls'),
    clearCalls: () => worker.request('fixture.clear'),
    /** Chrome's accessibility tree of the page, as text. */
    accessibility: async () => JSON.stringify((await send('Accessibility.getFullAXTree')).nodes),
    async screenshot(out) {
      // Without a height, the panel's picture is as tall as what is on it, scrolled or not.
      const tall =
        height !== undefined || page === 'tab'
          ? size.height
          : await evaluate(`Math.ceil(Math.max(120, ...[...document.querySelectorAll('body *')].map((n) => n.getBoundingClientRect().bottom + scrollY)))`)
      const { data } = await send('Page.captureScreenshot', {
        format: 'png',
        captureBeyondViewport: true,
        clip: { x: 0, y: 0, width, height: tall, scale: 1 }
      })
      await mkdir(dirname(resolve(out)), { recursive: true })
      await writeFile(out, Buffer.from(data, 'base64'))
    },
    async close() {
      closed = true
      worker.stop()
      browser.listeners.delete(sessionId)
      await browser.send('Target.closeTarget', { targetId }).catch(() => {})
    }
  }
}
