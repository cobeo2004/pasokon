// Runs the installed pasokon doctor and keeps only its safe memory and image rows.

import type { Deps } from '../deps.ts'

export const DOCTOR_TIMEOUT_MS = 25_000
export const DOCTOR_STDOUT_BYTES = 64 * 1024
export const DOCTOR_DETAIL_CHARS = 300
const IMAGE_COMMAND = /^docker pull [a-z0-9./:@_-]{1,200}$/
const CONTROL = /[\u0000-\u001F\u007F-\u009F]/

export type DoctorStatus = 'ok' | 'failed' | 'optional_missing' | 'skipped'

export type DoctorCheck = {
  status: DoctorStatus
  detail: string
  command: string | null
}

export type DoctorChecks = {
  memory: DoctorCheck
  image: DoctorCheck
}

type ObjectMap = Record<string, unknown>

const isObject = (value: unknown): value is ObjectMap =>
  typeof value === 'object' && value !== null && !Array.isArray(value)

const isStatus = (value: unknown): value is DoctorStatus =>
  value === 'ok' || value === 'failed' || value === 'optional_missing' || value === 'skipped'

const findCheck = (checks: unknown[], id: string): ObjectMap | undefined => {
  for (const item of checks) {
    if (isObject(item) && item.id === id) return item
  }
  return undefined
}

function parseCheck(raw: ObjectMap, id: 'memory' | 'image'): DoctorCheck | null {
  if (!isStatus(raw.status)) return null
  const detail = raw.detail
  if (
    typeof detail !== 'string' ||
    [...detail].length > DOCTOR_DETAIL_CHARS ||
    CONTROL.test(detail)
  ) {
    return null
  }
  let command: string | null = null
  if (raw.command !== null) {
    if (
      id !== 'image' ||
      typeof raw.command !== 'string' ||
      !IMAGE_COMMAND.test(raw.command)
    ) {
      return null
    }
    command = raw.command
  }
  return { status: raw.status, detail, command }
}

export function parseDoctorLine(text: string): DoctorChecks | null {
  let parsed: unknown
  try {
    parsed = JSON.parse(text.trim())
  } catch {
    return null
  }
  if (!isObject(parsed) || !Array.isArray(parsed.checks)) return null
  const memory = findCheck(parsed.checks, 'memory')
  const image = findCheck(parsed.checks, 'image')
  if (!memory || !image) return null
  const parsedMemory = parseCheck(memory, 'memory')
  const parsedImage = parseCheck(image, 'image')
  if (!parsedMemory || !parsedImage) return null
  return { memory: parsedMemory, image: parsedImage }
}

type StartedDoctor = {
  promise: Promise<DoctorChecks | null>
  cancel: () => void
}

function startDoctor(deps: Deps, path: string): StartedDoctor {
  let resolve: (value: DoctorChecks | null) => void = () => {}
  const promise = new Promise<DoctorChecks | null>((done) => {
    resolve = done
  })
  let child: ReturnType<Deps['spawn']>
  try {
    child = deps.spawn(path, ['doctor', '--json'], {
      stdio: 'pipe',
      shell: false,
      env: deps.env
    })
  } catch {
    return { promise: Promise.resolve(null), cancel: () => {} }
  }
  let settled = false
  let output = ''
  let bytes = 0
  let timer: (() => void) | null = null
  const finish = (value: DoctorChecks | null): void => {
    if (settled) return
    settled = true
    timer?.()
    timer = null
    resolve(value)
  }
  const kill = (): void => {
    try {
      child.kill('SIGTERM')
    } catch {
      // already gone
    }
  }
  child.stdin.on('error', () => {})
  child.stdout.on('error', () => {})
  child.stderr.on('error', () => {})
  child.stdout.on('data', (chunk: unknown) => {
    if (settled) return
    const text = String(chunk)
    bytes += new TextEncoder().encode(text).length
    if (bytes > DOCTOR_STDOUT_BYTES) {
      kill()
      finish(null)
      return
    }
    output += text
  })
  child.stderr.on('data', () => {})
  child.on('error', () => finish(null))
  child.on('close', () => finish(parseDoctorLine(output)))
  timer = deps.clock.setTimer(() => {
    timer = null
    kill()
    finish(null)
  }, DOCTOR_TIMEOUT_MS)
  try {
    child.stdin.end()
  } catch {
    finish(null)
  }
  return {
    promise,
    cancel() {
      kill()
      finish(null)
    }
  }
}

export type DoctorRunner = {
  wish(): void
  stop(): void
}

export function createDoctor({
  deps,
  program,
  currentRun,
  onResult
}: {
  deps: Deps
  program: () => string | null
  currentRun: () => number | null
  onResult: (result: DoctorChecks | null) => void
}): DoctorRunner {
  let stopped = false
  let running = false
  let pending = false
  let cancelActive: (() => void) | null = null

  function start(): void {
    if (stopped || running) {
      if (running) pending = true
      return
    }
    const path = program()
    const run = currentRun()
    if (!path || run === null) return
    running = true
    const started = startDoctor(deps, path)
    cancelActive = started.cancel
    void started.promise.then((result) => {
      cancelActive = null
      running = false
      if (stopped) return
      if (currentRun() === run) onResult(result)
      if (pending && !stopped) {
        pending = false
        start()
      }
    })
  }

  return {
    wish() {
      if (stopped) return
      if (running) {
        pending = true
        return
      }
      start()
    },
    stop() {
      stopped = true
      pending = false
      const cancel = cancelActive
      cancelActive = null
      cancel?.()
    }
  }
}
