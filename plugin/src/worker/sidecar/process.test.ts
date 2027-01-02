import { assert, test } from 'orca/testing'
import { fileURLToPath } from 'node:url'
import { fakeClock } from '../../ui/testing/fake-clock.ts'
import { realDeps, realSpawn, type Deps, type Spawn } from '../deps.ts'
import type { WorkerSettings } from '../settings.ts'
import { FakeChild } from '../testing/fake-spawn.ts'
import {
  FIRST_LINE_TIMEOUT_MS,
  LOG_MAX_LINES,
  LOG_WINDOW_MS,
  STOP_TIMEOUT_MS,
  startProcess,
  type FirstLine,
  type LineFailure
} from './process.ts'

const SCRIPT = fileURLToPath(new URL('../testing/fake-child.mjs', import.meta.url))

type Deferred<T> = { promise: Promise<T>; resolve: (value: T) => void }

function deferred<T>(): Deferred<T> {
  let resolve!: (value: T) => void
  const promise = new Promise<T>((done) => {
    resolve = done
  })
  return { promise, resolve }
}

function scriptHarness(mode: string, extraEnv: Record<string, string> = {}, clock = fakeClock(1000)) {
  const lines: string[] = []
  const signals: string[] = []
  const settings: string[] = []
  let starts = 0
  const spawn: Spawn = (_path, _args, options) => {
    starts += 1
    const base = realSpawn(process.execPath, [SCRIPT], {
      stdio: 'pipe',
      shell: false,
      env: { ...options.env, FAKE_CHILD_MODE: mode, ...extraEnv }
    })
    return {
      ...base,
      stdin: {
        write: (chunk: string) => {
          settings.push(chunk)
          base.stdin.write(chunk)
        },
        end: () => base.stdin.end(),
        on: (event, listener) => base.stdin.on(event, listener)
      },
      kill: (signal?: string) => {
        signals.push(signal ?? 'SIGTERM')
        base.kill(signal)
      }
    }
  }
  const deps: Deps = {
    ...realDeps(),
    clock,
    spawn,
    env: { ...process.env, PATH: process.env.PATH ?? '/usr/bin:/bin' }
  }
  return { clock, deps, settings, signals, log: (line: string) => lines.push(line), lines, starts: () => starts }
}

function start(
  deps: Deps,
  log: (line: string) => void,
  settings: WorkerSettings = {
    idleSuspendMinutes: 30,
    mcpMode: 'codemode',
    syncMaxMegabytes: 100,
    syncMaxFiles: 5000
  }
): {
  proc: ReturnType<typeof startProcess>
  first: Deferred<FirstLine>
  failure: Deferred<LineFailure>
  exit: Deferred<number | null>
} {
  const first = deferred<FirstLine>()
  const failure = deferred<LineFailure>()
  const exit = deferred<number | null>()
  const proc = startProcess({
    path: '/fake/pasokon',
    settings,
    deps,
    log,
    onFirstLine: (line) => first.resolve(line),
    onFailure: (reason) => failure.resolve(reason),
    onExit: (code) => exit.resolve(code)
  })
  return { proc, first, failure, exit }
}

test('start writes the settings line, reads the ready line, and stop closes stdin without a signal', async () => {
  const h = scriptHarness('ready')
  const run = start(h.deps, h.log, {
    idleSuspendMinutes: 45,
    mcpMode: 'direct',
    syncMaxMegabytes: 12,
    syncMaxFiles: 34
  })
  const line = await run.first.promise
  assert.ok(line.ready)
  assert.equal(typeof line.port, 'number')
  assert.equal(typeof line.operatorToken, 'string')
  assert.equal((line.operatorToken as string).length, 32)
  assert.equal(line.version, '0.1.0')
  assert.equal(line.protocol, 1)
  assert.deepEqual(h.settings, [
    '{"protocol":1,"settings":{"idleSuspendMinutes":45,"mcpMode":"direct","syncMaxBytes":12582912,"syncMaxFiles":34}}\n'
  ])

  await run.proc.stop()
  assert.equal(run.proc.ended, true)
  assert.deepEqual(h.signals, [], 'stop sends no signal')
  assert.deepEqual(await run.exit.promise, 0)
})

test('a ready:false line is parsed with its error', async () => {
  const h = scriptHarness('ready-false', { FAKE_CHILD_MESSAGE: 'Another pasokon service is already running.' })
  const run = start(h.deps, h.log)
  const line = await run.first.promise
  assert.equal(line.ready, false)
  assert.equal(!line.ready && line.code, 'backend_failed')
  assert.equal(!line.ready && line.message, 'Another pasokon service is already running.')
  await run.proc.stop()
  assert.deepEqual(h.signals, [])
})

test('no first line within 60 s fails with timeout', async () => {
  const h = scriptHarness('silent')
  const run = start(h.deps, h.log)
  await h.clock.advance(FIRST_LINE_TIMEOUT_MS - 1)
  let failed = false
  void run.failure.promise.then(() => {
    failed = true
  })
  await Promise.resolve()
  assert.equal(failed, false)
  await h.clock.advance(1)
  assert.equal(await run.failure.promise, 'timeout')
  await run.proc.stop()
  assert.deepEqual(h.signals, [])
})

test('half a line is not ready: closing before the newline fails as closed', async () => {
  const h = scriptHarness('half-exit')
  const run = start(h.deps, h.log)
  assert.equal(await run.failure.promise, 'closed')
  await run.proc.stop()
})

test('half a line that never ends fails at 60 s and is never parsed as ready', async () => {
  const h = scriptHarness('half')
  const run = start(h.deps, h.log)
  let ready = false
  void run.first.promise.then(() => {
    ready = true
  })
  await h.clock.advance(FIRST_LINE_TIMEOUT_MS)
  assert.equal(await run.failure.promise, 'timeout')
  assert.equal(ready, false)
  await run.proc.stop()
})

test('a wrong protocol or version is delivered to the supervisor as the raw fields', async () => {
  const protocol = scriptHarness('wrong-protocol')
  const one = start(protocol.deps, protocol.log)
  const line = await one.first.promise
  assert.ok(line.ready)
  assert.equal(line.protocol, 2)
  assert.equal(line.version, '0.1.0')
  await one.proc.stop()

  const version = scriptHarness('wrong-version')
  const two = start(version.deps, version.log)
  const other = await two.first.promise
  assert.ok(other.ready)
  assert.equal(other.protocol, 1)
  assert.equal(other.version, '9.9.9')
  await two.proc.stop()
})

test('1 MiB of stderr does not block the daemon, and only 20 lines per 10 s are logged', async () => {
  const h = scriptHarness('stderr-flood')
  const run = start(h.deps, h.log)
  const line = await run.first.promise
  assert.ok(line.ready)
  for (let i = 0; i < 200 && h.lines.length < LOG_MAX_LINES; i++) {
    await new Promise<void>((resolve) => setImmediate(resolve))
  }
  assert.equal(h.lines.length, LOG_MAX_LINES)
  await run.proc.stop()
})

test('the stderr log window opens again after 10 s', async () => {
  const clock = fakeClock(5000)
  const lines: string[] = []
  const child = new FakeChild({ closeOnStdinEnd: true })
  const deps: Deps = {
    ...realDeps(),
    clock,
    env: {},
    spawn: () => child
  }
  const run = start(deps, (line) => lines.push(line))
  child.emitStderr(Array.from({ length: 25 }, (_, i) => `line ${i}\n`).join(''))
  assert.equal(lines.length, LOG_MAX_LINES)
  await clock.advance(LOG_WINDOW_MS - 1)
  child.emitStderr('later\n')
  assert.equal(lines.length, LOG_MAX_LINES)
  await clock.advance(1)
  child.emitStderr(Array.from({ length: 25 }, (_, i) => `next ${i}\n`).join(''))
  assert.equal(lines.length, LOG_MAX_LINES * 2)
  assert.equal(lines.at(-1), 'next 19')
  await run.proc.stop()
})

test('stop waits up to 35 s for a child that does not exit, and sends no signal', async () => {
  const clock = fakeClock(0)
  const child = new FakeChild({ closeOnStdinEnd: false })
  const deps: Deps = { ...realDeps(), clock, env: {}, spawn: () => child }
  const run = start(deps, () => {})
  let stopped = false
  const stopping = run.proc.stop().then(() => {
    stopped = true
  })
  assert.equal(child.stdinClosed, true)
  await clock.advance(STOP_TIMEOUT_MS - 1)
  assert.equal(stopped, false)
  await clock.advance(1)
  await stopping
  assert.equal(stopped, true)
  assert.deepEqual(child.signals, [])
})
