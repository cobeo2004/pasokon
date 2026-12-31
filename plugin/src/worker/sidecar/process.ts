// One run of the pasokon daemon: start it, read the first stdout line and always drain both pipes.

import type { Deps } from '../deps.ts'
import type { WorkerSettings } from '../settings.ts'

export const FIRST_LINE_TIMEOUT_MS = 60_000
export const MAX_LINE_BYTES = 64 * 1024
export const STOP_TIMEOUT_MS = 35_000
export const LOG_WINDOW_MS = 10_000
export const LOG_MAX_LINES = 20

export type FirstLine =
  | { ready: true; port: unknown; operatorToken: unknown; version: unknown; protocol: unknown }
  | { ready: false; code: unknown; message: unknown }

export type LineFailure = 'timeout' | 'too_long' | 'malformed' | 'closed'

export type ProcessRun = {
  stop(): Promise<void>
  readonly ended: boolean
  readonly pid: number | undefined
}

export type ProcessOptions = {
  path: string
  settings: WorkerSettings
  deps: Deps
  log: (line: string) => void
  onFirstLine: (line: FirstLine) => void
  onFailure: (reason: LineFailure) => void
  onExit: (code: number | null) => void
}

const byteLength = (text: string): number => new TextEncoder().encode(text).length

export function startProcess(options: ProcessOptions): ProcessRun {
  const { deps } = options
  const child = deps.spawn(options.path, ['daemon', '--stdio-parent'], {
    stdio: 'pipe',
    shell: false,
    env: deps.env
  })
  child.stdin.on('error', () => {})
  child.stdout.on('error', () => {})
  child.stderr.on('error', () => {})

  let ended = false
  let stopRequested = false
  let stopResolve: (() => void) | null = null
  let stopPromise: Promise<void> | null = null
  let stopTimer: (() => void) | null = null

  let firstDone = false
  let stdout = ''
  let timeoutTimer: (() => void) | null = null

  let stderr = ''
  let windowStart = deps.clock.now()
  let logged = 0

  const clearFirstTimer = (): void => {
    timeoutTimer?.()
    timeoutTimer = null
  }

  const lineLog = (line: string): void => {
    const now = deps.clock.now()
    if (now - windowStart >= LOG_WINDOW_MS) {
      windowStart = now
      logged = 0
    }
    if (logged >= LOG_MAX_LINES) return
    logged += 1
    options.log(line)
  }

  const readStdout = (text: string): void => {
    if (firstDone) return
    stdout += text
    const newline = stdout.indexOf('\n')
    if (newline < 0) {
      if (byteLength(stdout) > MAX_LINE_BYTES) {
        firstDone = true
        clearFirstTimer()
        options.onFailure('too_long')
      }
      return
    }
    let line = stdout.slice(0, newline)
    if (line.endsWith('\r')) line = line.slice(0, -1)
    stdout = ''
    firstDone = true
    clearFirstTimer()
    if (byteLength(line) > MAX_LINE_BYTES) {
      options.onFailure('too_long')
      return
    }
    let parsed: unknown
    try {
      parsed = JSON.parse(line)
    } catch {
      options.onFailure('malformed')
      return
    }
    if (!parsed || typeof parsed !== 'object') {
      options.onFailure('malformed')
      return
    }
    const record = parsed as Record<string, unknown>
    if (record.ready === true) {
      options.onFirstLine({
        ready: true,
        port: record.port,
        operatorToken: record.operatorToken,
        version: record.version,
        protocol: record.protocol
      })
      return
    }
    if (record.ready === false) {
      const error = record.error
      if (!error || typeof error !== 'object') {
        options.onFailure('malformed')
        return
      }
      const { code, message } = error as Record<string, unknown>
      if (typeof code !== 'string' || typeof message !== 'string') {
        options.onFailure('malformed')
        return
      }
      options.onFirstLine({ ready: false, code, message })
      return
    }
    options.onFailure('malformed')
  }

  const readStderr = (text: string): void => {
    stderr += text
    for (;;) {
      const newline = stderr.indexOf('\n')
      if (newline < 0) break
      let line = stderr.slice(0, newline)
      if (line.endsWith('\r')) line = line.slice(0, -1)
      stderr = stderr.slice(newline + 1)
      if (line.length > 0) lineLog(line)
    }
    if (stderr.length > MAX_LINE_BYTES) stderr = ''
  }

  child.stdout.on('data', (chunk: unknown) => readStdout(String(chunk)))
  child.stderr.on('data', (chunk: unknown) => readStderr(String(chunk)))

  timeoutTimer = deps.clock.setTimer(() => {
    timeoutTimer = null
    if (firstDone || ended || stopRequested) return
    firstDone = true
    options.onFailure('timeout')
  }, FIRST_LINE_TIMEOUT_MS)

  const finishStop = (): void => {
    stopTimer?.()
    stopTimer = null
    const resolve = stopResolve
    stopResolve = null
    resolve?.()
  }

  const close = (code: number | null): void => {
    if (ended) return
    ended = true
    clearFirstTimer()
    if (!firstDone && !stopRequested) {
      firstDone = true
      options.onFailure('closed')
    }
    finishStop()
    options.onExit(code)
  }

  child.on('close', (code: unknown) => close(typeof code === 'number' ? code : null))
  child.on('error', () => close(null))

  const settingsLine = JSON.stringify({
    protocol: 1,
    settings: {
      idleSuspendMinutes: options.settings.idleSuspendMinutes,
      mcpMode: options.settings.mcpMode
    }
  })
  try {
    child.stdin.write(`${settingsLine}\n`)
  } catch {
    close(null)
  }

  return {
    get ended() {
      return ended
    },
    get pid() {
      return child.pid
    },
    stop() {
      if (stopPromise) return stopPromise
      stopRequested = true
      clearFirstTimer()
      stopPromise = new Promise<void>((resolve) => {
        if (ended) {
          resolve()
          return
        }
        stopResolve = resolve
        stopTimer = deps.clock.setTimer(finishStop, STOP_TIMEOUT_MS)
      })
      try {
        child.stdin.end()
      } catch {
        finishStop()
      }
      return stopPromise
    }
  }
}
