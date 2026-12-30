// Draws a fixture page in headless Chrome, with the real fixture worker behind a stand-in `orca`, so
// a state can be looked at and driven without Orca. It starts its own Chrome on its own temporary
// profile, and closes only that.
//
//   node plugin/test-fixture/preview.mjs --page panel --scenario lease-asks --theme dark --width 280 --out asks.png
//   node plugin/test-fixture/preview.mjs --page tab --width 1280 --act '[{"click":".pk-canvas"},{"type":"ls"}]' --out typed.png
//   node plugin/test-fixture/preview.mjs --batch shots.json     (a list of the same options; 3 pages at once)
//
// Act steps, in page pixels: {"click": [x,y] | "selector"}, {"hover": …}, {"drag": [x1,y1,x2,y2]},
// {"type": "text"}, {"key": "Enter" | "Meta+v" | "Control+Alt"}, {"down": "Shift"}, {"up": "Shift"},
// {"rightclick": …}, {"wheel": [x,y,dx,dy]}, {"wait": ms},
// {"fixture": {"name": "fixture.act", "input": {…}}}, and {"hold": "lease.take"} / {"release": …},
// which keep an answer back.

import { spawn } from 'node:child_process'
import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises'
import { createServer } from 'node:http'
import { stripTypeScriptTypes } from 'node:module'
import { tmpdir } from 'node:os'
import { dirname, extname, join, resolve, sep } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { parseArgs } from 'node:util'
import activate from './worker.ts'

const CHROME = '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome'
const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const AT_ONCE = 3
const TYPES = { '.html': 'text/html', '.ts': 'text/javascript', '.js': 'text/javascript', '.css': 'text/css' }

// Approximate: a neutral light and dark palette, not Orca's own values. Good enough to judge layout,
// not to judge contrast against the real theme.
const SHARED = { radius: '6px', 'font-sans': '-apple-system, system-ui, sans-serif', 'font-mono': 'ui-monospace, Menlo, monospace' }
const THEMES = {
  light: {
    ...SHARED,
    background: '#ffffff',
    foreground: '#0a0a0a',
    popover: '#ffffff',
    'popover-foreground': '#0a0a0a',
    primary: '#171717',
    'primary-foreground': '#fafafa',
    secondary: '#f4f4f5',
    'secondary-foreground': '#18181b',
    muted: '#f4f4f5',
    'muted-foreground': '#6b6b73',
    accent: '#e8e8ea',
    'accent-foreground': '#18181b',
    destructive: '#c81e1e',
    'destructive-foreground': '#ffffff',
    border: '#dedee2',
    input: '#d4d4d8',
    ring: '#7a7a85'
  },
  dark: {
    ...SHARED,
    background: '#121212',
    foreground: '#f4f4f5',
    popover: '#1c1c1e',
    'popover-foreground': '#f4f4f5',
    primary: '#e4e4e7',
    'primary-foreground': '#18181b',
    secondary: '#27272a',
    'secondary-foreground': '#f4f4f5',
    muted: '#1f1f22',
    'muted-foreground': '#a1a1aa',
    accent: '#323236',
    'accent-foreground': '#fafafa',
    destructive: '#ff6b6b',
    'destructive-foreground': '#1a0606',
    border: '#2e2e32',
    input: '#3f3f46',
    ring: '#8a8a94'
  }
}

/** Puts the theme where Orca puts it: the variables, and a `light` or `dark` class on `<html>`. */
function themed(html, theme) {
  const variables = Object.entries(THEMES[theme]).map(([name, value]) => `--orca-${name}: ${value};`)
  return html
    .replace('<html>', `<html class="${theme}">`)
    .replace('<head>', `<head><style>:root { color-scheme: ${theme}; ${variables.join(' ')} }</style>`)
}

/** The plugin folder on 127.0.0.1, with the types stripped as Orca strips them. */
async function serve() {
  const server = createServer(async (request, response) => {
    const url = new URL(request.url, 'http://preview')
    if (url.pathname === '/favicon.ico') return void response.writeHead(204).end()
    const file = resolve(ROOT, `.${decodeURIComponent(url.pathname)}`)
    const type = TYPES[extname(file)]
    if (!type || !file.startsWith(ROOT + sep)) return void response.writeHead(404).end()
    try {
      let body = await readFile(file, 'utf8')
      if (file.endsWith('.ts')) body = stripTypeScriptTypes(body)
      if (file.endsWith('.html')) body = themed(body, url.searchParams.get('theme') === 'dark' ? 'dark' : 'light')
      response.writeHead(200, { 'content-type': `${type}; charset=utf-8`, 'cache-control': 'no-store' }).end(body)
    } catch {
      response.writeHead(404).end()
    }
  })
  await new Promise((ready) => server.listen(0, '127.0.0.1', ready))
  return server
}

/** One fixture worker for one page, with that page as its only surface. */
function startWorker(kind, post) {
  const handlers = new Map()
  const timers = new Set()
  const panel = { id: `preview-${kind}`, surface: kind === 'tab' ? 'editor' : 'panel', contributionId: kind }
  const orca = {
    panels: {
      handle: (name, run) => handlers.set(name, run),
      post(event, payload, options) {
        if (!options?.panel || options.panel === panel.id) post(event, payload)
      }
    }
  }
  activate(orca, {
    now: () => Date.now(),
    setTimer(run, ms) {
      const timer = setTimeout(() => {
        timers.delete(timer)
        run()
      }, ms)
      timers.add(timer)
      return () => {
        clearTimeout(timer)
        timers.delete(timer)
      }
    }
  })
  return {
    async request(name, input) {
      const handler = handlers.get(name)
      if (!handler) throw Object.assign(new Error(`No handler for ${name}.`), { code: 'unknown_method' })
      const answer = await handler(input, { panel, signal: new AbortController().signal })
      return structuredClone(answer ?? null)
    },
    stop() {
      for (const timer of timers) clearTimeout(timer)
      timers.clear()
    }
  }
}

/** Runs in the page before its own scripts. Requests and posts go through the DevTools connection. */
function standIn(file) {
  const waiting = new Map()
  const handlers = new Map()
  let next = 0
  const tell = (message) => window.pkBridge(JSON.stringify(message))
  window.__pk = {
    reply(id, ok, value) {
      const found = waiting.get(id)
      if (!found) return
      waiting.delete(id)
      clearTimeout(found.timer)
      if (ok) found.resolve(value)
      else found.reject(Object.assign(new Error(value.message), value))
    },
    post(event, payload) {
      for (const handler of handlers.get(event) ?? []) handler(payload)
    }
  }
  window.orca = {
    locale: 'en-AU',
    plugin: {
      request(name, input, options) {
        return new Promise((resolve, reject) => {
          const id = ++next
          const timer = setTimeout(() => {
            waiting.delete(id)
            reject(Object.assign(new Error('Timed out.'), { code: 'timeout' }))
          }, options?.timeoutMs ?? 30_000)
          waiting.set(id, { resolve, reject, timer })
          tell({ id, name, input })
        })
      },
      on(event, handler) {
        handlers.set(event, (handlers.get(event) ?? new Set()).add(handler))
        return { dispose: () => handlers.get(event).delete(handler) }
      }
    },
    // The fixture has no settings capability.
    settings: {
      get: () => Promise.reject(Object.assign(new Error('Not granted.'), { code: 'capability_denied' })),
      onDidChange: () => ({ dispose() {} })
    },
    shell: {
      openExternal(url) {
        tell({ note: 'openExternal', detail: url })
        return Promise.resolve({ opened: true })
      }
    },
    files: {
      saveAs(options) {
        tell({ note: 'saveAs', detail: options.name ?? null })
        return Promise.resolve({ saved: true })
      }
    },
    document: {
      onDidChange(handler) {
        setTimeout(() => handler({ content: { kind: 'text', text: file } }), 0)
        return { dispose() {} }
      }
    }
  }
}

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

const MODIFIERS = { Alt: 1, Control: 2, Meta: 4, Shift: 8 }
const KEYS = {
  Enter: ['Enter', 13, '\r'],
  Escape: ['Escape', 27],
  Tab: ['Tab', 9],
  Backspace: ['Backspace', 8],
  ArrowLeft: ['ArrowLeft', 37],
  ArrowUp: ['ArrowUp', 38],
  ArrowRight: ['ArrowRight', 39],
  ArrowDown: ['ArrowDown', 40],
  Home: ['Home', 36],
  End: ['End', 35],
  Control: ['ControlLeft', 17],
  Alt: ['AltLeft', 18],
  Meta: ['MetaLeft', 91],
  Shift: ['ShiftLeft', 16],
  ' ': ['Space', 32, ' '],
  '-': ['Minus', 189, '-'],
  '=': ['Equal', 187, '='],
  '.': ['Period', 190, '.'],
  ',': ['Comma', 188, ','],
  '/': ['Slash', 191, '/'],
  ';': ['Semicolon', 186, ';']
}

function describeKey(key) {
  const named = KEYS[key]
  if (named) {
    const [code, windowsVirtualKeyCode, text] = named
    return { key, code, windowsVirtualKeyCode, text }
  }
  const upper = key.toUpperCase()
  if (/^[A-Z]$/.test(upper)) return { key, code: `Key${upper}`, windowsVirtualKeyCode: upper.charCodeAt(0), text: key }
  if (/^\d$/.test(key)) return { key, code: `Digit${key}`, windowsVirtualKeyCode: key.charCodeAt(0), text: key }
  return { key, code: '', windowsVirtualKeyCode: 0, text: key }
}

/** Starts Chrome and the file server. `open` gives a page; `close` leaves nothing behind. */
export async function launch() {
  const profile = await mkdtemp(join(tmpdir(), 'pasokon-preview-'))
  const server = await serve()
  const origin = `http://127.0.0.1:${server.address().port}`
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
    server.closeAllConnections()
    server.close()
    await rm(profile, { recursive: true, force: true, maxRetries: 20, retryDelay: 100 })
  }

  try {
    browser = await connect(await debuggerUrl(profile, chrome))
  } catch (error) {
    await close()
    throw error
  }

  async function open({
    page = 'panel',
    scenario = 'agent-working',
    theme = 'light',
    width = page === 'tab' ? 1280 : 280,
    height,
    file = '{"version":1,"spaceId":"app"}'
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
    const worker = startWorker(page, (event, payload) => !closed && deliver('post', event, payload))
    const set = await worker.request('fixture.set', { name: scenario })
    if (!set.ok) throw new Error(set.error.message)

    /** Requests whose answer is being kept back, by name. */
    const held = new Map()
    async function answer({ id, name, input }) {
      if (held.has(name)) return void held.get(name).push({ id, name, input })
      try {
        const value = await worker.request(name, input)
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

    const mouse = (type, [x, y], more) => send('Input.dispatchMouseEvent', { type, x, y, ...more })

    async function point(target) {
      if (Array.isArray(target)) return target
      const found = await evaluate(`(() => {
        const node = [...document.querySelectorAll(${JSON.stringify(target)})].find((n) => n.getClientRects().length)
        if (!node) return null
        node.scrollIntoView({ block: 'nearest' })
        const box = node.getBoundingClientRect()
        return [box.x + box.width / 2, box.y + box.height / 2]
      })()`)
      if (!found) throw new Error(`Nothing on show matches ${target}.`)
      return found
    }

    function keyEvent(type, name, modifiers) {
      const { text, ...key } = describeKey(name)
      // With Control, Command or Option held a key types nothing.
      const types = text && !(modifiers & (MODIFIERS.Alt | MODIFIERS.Control | MODIFIERS.Meta))
      const down = type === 'keyDown'
      return send('Input.dispatchKeyEvent', {
        ...key,
        modifiers,
        type: down ? (types ? 'keyDown' : 'rawKeyDown') : 'keyUp',
        ...(down && types ? { text, unmodifiedText: text } : {})
      })
    }

    /** Presses the keys of `Control+Alt` in order, then lets them go in reverse. */
    async function press(combination) {
      const names = combination === '+' ? ['+'] : combination.split('+')
      let modifiers = 0
      for (const name of names) await keyEvent('keyDown', name, (modifiers |= MODIFIERS[name] ?? 0))
      for (const name of names.reverse()) await keyEvent('keyUp', name, (modifiers &= ~(MODIFIERS[name] ?? 0)))
    }

    const steps = {
      async click(target) {
        const at = await point(target)
        await mouse('mouseMoved', at)
        await mouse('mousePressed', at, { button: 'left', buttons: 1, clickCount: 1 })
        await mouse('mouseReleased', at, { button: 'left', buttons: 0, clickCount: 1 })
      },
      async rightclick(target) {
        const at = await point(target)
        await mouse('mouseMoved', at)
        await mouse('mousePressed', at, { button: 'right', buttons: 2, clickCount: 1 })
        await mouse('mouseReleased', at, { button: 'right', buttons: 0, clickCount: 1 })
      },
      hover: async (target) => mouse('mouseMoved', await point(target)),
      async drag([x1, y1, x2, y2]) {
        await mouse('mouseMoved', [x1, y1])
        await mouse('mousePressed', [x1, y1], { button: 'left', buttons: 1, clickCount: 1 })
        for (let i = 1; i <= 8; i++) {
          await mouse('mouseMoved', [x1 + ((x2 - x1) * i) / 8, y1 + ((y2 - y1) * i) / 8], { button: 'left', buttons: 1 })
          await sleep(20)
        }
        await mouse('mouseReleased', [x2, y2], { button: 'left', buttons: 0, clickCount: 1 })
      },
      async type(text) {
        for (const character of text) {
          const modifiers = /^[A-Z]$/.test(character) ? MODIFIERS.Shift : 0
          await keyEvent('keyDown', character, modifiers)
          await keyEvent('keyUp', character, modifiers)
        }
      },
      key: press,
      down: (name) => keyEvent('keyDown', name, MODIFIERS[name] ?? 0),
      up: (name) => keyEvent('keyUp', name, 0),
      wheel: ([x, y, deltaX, deltaY]) => mouse('mouseWheel', [x, y], { deltaX, deltaY }),
      wait: (ms) => sleep(ms),
      async fixture({ name, input }) {
        const answered = await worker.request(name, input)
        if (answered && answered.ok === false) throw new Error(`${name}: ${answered.error.message}`)
      },
      hold: async (name) => void held.set(name, held.get(name) ?? []),
      async release(name) {
        const kept = held.get(name) ?? []
        held.delete(name)
        for (const message of kept) await answer(message)
      }
    }

    const size = { width, height: height ?? (page === 'tab' ? 800 : 720) }
    await send('Runtime.enable')
    await send('Page.enable')
    await send('Log.enable')
    await send('Runtime.addBinding', { name: 'pkBridge' })
    await send('Emulation.setFocusEmulationEnabled', { enabled: true })
    await send('Emulation.setDeviceMetricsOverride', { ...size, deviceScaleFactor: 1, mobile: false })
    await send('Page.addScriptToEvaluateOnNewDocument', { source: `(${standIn})(${JSON.stringify(file)})` })
    await send('Page.navigate', { url: `${origin}/test-fixture/pages/${page}.html?theme=${theme}` })
    await waitFor(`document.querySelector('.fx-head') !== null`, { what: 'the page to start' })

    return {
      errors,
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
      async screenshot(out) {
        // Without a height, the panel's picture is as tall as what is on it.
        const tall =
          height !== undefined || page === 'tab'
            ? size.height
            : await evaluate(`Math.ceil(Math.max(120, ...[...document.querySelectorAll('body *')].map((n) => n.getBoundingClientRect().bottom)))`)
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

  return { open, close, pid: chrome.pid, profile }
}

async function shoot(preview, shot) {
  let page
  try {
    page = await preview.open(shot)
    await sleep(shot.wait ?? 700)
    for (const step of shot.act ?? []) await page.act(step)
    await sleep(250)
    if (shot.out) await page.screenshot(shot.out)
    return { out: shot.out, calls: await page.calls(), errors: page.errors, threw: page.threw }
  } catch (error) {
    return { out: shot.out, failed: error.message, errors: page?.errors ?? [], threw: page?.threw ?? false }
  } finally {
    await page?.close()
  }
}

async function main() {
  const { values } = parseArgs({
    options: Object.fromEntries(
      ['page', 'scenario', 'theme', 'width', 'height', 'act', 'out', 'batch', 'wait', 'file'].map((name) => [name, { type: 'string' }])
    )
  })
  const number = (text) => (text === undefined ? undefined : Number(text))
  const shots = values.batch
    ? JSON.parse(await readFile(values.batch, 'utf8'))
    : [
        {
          ...values,
          width: number(values.width),
          height: number(values.height),
          wait: number(values.wait),
          act: values.act && [JSON.parse(values.act)].flat()
        }
      ]
  if (!values.batch && !values.out) throw new Error('Name the picture with --out <png>.')

  const preview = await launch()
  const stop = () => void preview.close().finally(() => process.exit(130))
  process.once('SIGINT', stop)
  process.once('SIGTERM', stop)
  const results = []
  try {
    let next = 0
    const lane = async () => {
      for (let i = next++; i < shots.length; i = next++) results[i] = await shoot(preview, shots[i])
    }
    await Promise.all(Array.from({ length: Math.min(AT_ONCE, shots.length) }, lane))
  } finally {
    await preview.close()
  }
  console.log(JSON.stringify(values.batch ? results : results[0], null, 2))
  if (results.some((result) => result.threw || result.failed)) process.exitCode = 1
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) await main()
