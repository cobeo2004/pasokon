// The fake child process and fake spawn used by worker and process tests.

import type { ChildLike, Spawn, SpawnOptions } from '../deps.ts'
import { WORKER_VERSION } from '../sidecar/supervisor.ts'

export type Listener = (...args: any[]) => void

function emitter() {
  const map = new Map<string, Listener[]>()
  return {
    on(event: string, listener: Listener) {
      const list = map.get(event) ?? []; list.push(listener); map.set(event, list)
    },
    emit(event: string, ...args: unknown[]) {
      for (const listener of [...(map.get(event) ?? [])]) listener(...args)
    }
  }
}

export class FakeChild implements ChildLike {
  readonly signals: string[] = []; readonly stdinWrites: string[] = []
  pid = 4242; stdinClosed = false; closed = false
  private readonly childEvents = emitter()
  private readonly stdoutEvents = emitter()
  private readonly stderrEvents = emitter()
  private readonly stdinEvents = emitter()
  private readonly closeOnStdinEnd: boolean; private readonly closeOnKill: boolean
  stdin; stdout; stderr

  constructor(options: { closeOnStdinEnd?: boolean; closeOnKill?: boolean } = {}) {
    this.closeOnStdinEnd = options.closeOnStdinEnd === true
    this.closeOnKill = options.closeOnKill === true
    const stdinEvents = this.stdinEvents
    this.stdin = {
      write: (chunk: string): void => {
        this.stdinWrites.push(chunk); stdinEvents.emit('data', chunk)
      },
      end: (): void => {
        if (this.stdinClosed) return
        this.stdinClosed = true; stdinEvents.emit('end')
        if (this.closeOnStdinEnd) queueMicrotask(() => this.close(0))
      },
      on: (event: string, listener: Listener): void => stdinEvents.on(event, listener)
    }
    const stdoutEvents = this.stdoutEvents
    this.stdout = {
      on: (event: string, listener: Listener) => stdoutEvents.on(event, listener),
      setEncoding: (): void => {}
    }
    const stderrEvents = this.stderrEvents
    this.stderr = {
      on: (event: string, listener: Listener) => stderrEvents.on(event, listener),
      setEncoding: (): void => {}
    }
  }

  on(event: string, listener: Listener): void {
    this.childEvents.on(event, listener)
  }

  emitStdout(text: string): void { this.stdoutEvents.emit('data', text) }
  emitStderr(text: string): void { this.stderrEvents.emit('data', text) }
  emitLine(value: unknown): void { this.emitStdout(`${JSON.stringify(value)}\n`) }

  close(code: number | null = 0): void {
    if (this.closed) return
    this.closed = true; this.childEvents.emit('close', code, null)
  }

  kill(signal = 'SIGTERM'): void {
    this.signals.push(signal)
    if (this.closeOnKill) queueMicrotask(() => this.close(null))
  }
}

export type FakeReady = { port: number; token: string; version?: string; protocol?: number }

export type FakeBehavior =
  | { kind: 'ready' } | { kind: 'silent' }
  | { kind: 'readyFalse'; message?: string }
  | { kind: 'wrongProtocol' } | { kind: 'wrongVersion' } | { kind: 'half' }
  | { kind: 'exitBeforeLine'; stderr?: string }
  | { kind: 'brokenLine' } | { kind: 'badPort' } | { kind: 'badToken' }

export type FakeSpawnRecord = { path: string; args: string[]; options: SpawnOptions; child: FakeChild; settings: string[] }

export type FakeDoctorBehavior = { stdout?: string; stderr?: string; code?: number | null; hang?: boolean }

export type FakeDoctorRecord = { path: string; args: string[]; options: SpawnOptions; child: FakeChild }

export const SKIPPED_DOCTOR_OUTPUT = JSON.stringify({
  ok: true,
  checks: [
    { id: 'memory', title: 'Docker memory', status: 'skipped', detail: 'Docker has to run first.', command: null },
    { id: 'image', title: 'Desktop image', status: 'skipped', detail: 'Docker has to run first.', command: null }
  ]
})

export type FakeShellRecord = { path: string; args: string[]; options: SpawnOptions; child: FakeChild }

export type FakePathResult = { output: string; code: number | null; hang: boolean }

export type FakeSpawner = {
  spawn: Spawn; children: FakeSpawnRecord[]; doctors: FakeDoctorRecord[]; shells: FakeShellRecord[]
  behavior: FakeBehavior; doctorBehavior: FakeDoctorBehavior; closeOnStdinEnd: boolean
  readyFor: () => FakeReady; pathResult: FakePathResult; signals(): string[]
}

export function createFakeSpawner(
  options: {
    ready?: () => FakeReady; behavior?: FakeBehavior; doctorBehavior?: FakeDoctorBehavior
    closeOnStdinEnd?: boolean; pathResult?: Partial<FakePathResult>
  } = {}
): FakeSpawner {
  const spawner: FakeSpawner = {
    spawn: (path, args, spawnOptions) => spawnImpl(spawner, path, args, spawnOptions),
    children: [], doctors: [], shells: [],
    behavior: options.behavior ?? { kind: 'ready' },
    doctorBehavior: options.doctorBehavior ?? { stdout: SKIPPED_DOCTOR_OUTPUT, code: 0 },
    closeOnStdinEnd: options.closeOnStdinEnd ?? true,
    readyFor: options.ready ?? (() => ({ port: 1, token: 'token-OP-SECRET' })),
    pathResult: { output: '/usr/local/bin/pasokon\n', code: 0, hang: false, ...options.pathResult },
    signals: () => spawner.children.flatMap((record) => record.child.signals)
  }
  return spawner
}

function spawnImpl(spawner: FakeSpawner, path: string, args: string[], options: SpawnOptions): FakeChild {
  const isDaemon = args[0] === 'daemon' && args[1] === '--stdio-parent'
  if (isDaemon) {
    const child = new FakeChild({ closeOnStdinEnd: spawner.closeOnStdinEnd })
    const record: FakeSpawnRecord = { path, args, options, child, settings: child.stdinWrites }
    spawner.children.push(record)
    queueMicrotask(() => {
      const behavior = spawner.behavior
      const ready = spawner.readyFor()
      if (behavior.kind === 'ready') {
        child.emitLine({
          ready: true,
          port: ready.port,
          operatorToken: ready.token,
          version: ready.version ?? WORKER_VERSION,
          protocol: ready.protocol ?? 1
        })
      } else if (behavior.kind === 'readyFalse') {
        child.emitLine({
          ready: false,
          error: {
            code: 'backend_failed',
            message: behavior.message ?? 'Another pasokon service is already running.'
          }
        })
      } else if (behavior.kind === 'wrongProtocol') {
        child.emitLine({ ready: true, port: ready.port, operatorToken: ready.token, version: WORKER_VERSION, protocol: 2 })
      } else if (behavior.kind === 'wrongVersion') {
        child.emitLine({ ready: true, port: ready.port, operatorToken: ready.token, version: '9.9.9', protocol: 1 })
      } else if (behavior.kind === 'half') {
        child.emitStdout('{"ready":true')
      } else if (behavior.kind === 'exitBeforeLine') {
        if (behavior.stderr) child.emitStderr(behavior.stderr)
        child.close(2)
      } else if (behavior.kind === 'brokenLine') {
        child.emitStdout('usage: pasokon daemon --stdio-parent\n')
      } else if (behavior.kind === 'badPort') {
        child.emitLine({ ready: true, port: 'not-a-port', operatorToken: ready.token, version: WORKER_VERSION, protocol: 1 })
      } else if (behavior.kind === 'badToken') {
        child.emitLine({ ready: true, port: ready.port, operatorToken: '', version: WORKER_VERSION, protocol: 1 })
      }
    })
    return child
  }
  const isDoctor = args[0] === 'doctor' && args[1] === '--json'
  if (isDoctor) {
    const child = new FakeChild({ closeOnKill: true })
    spawner.doctors.push({ path, args, options, child })
    queueMicrotask(() => {
      const behavior = spawner.doctorBehavior
      if (behavior.hang) return
      if (behavior.stderr) child.emitStderr(behavior.stderr)
      if (behavior.stdout) child.emitStdout(behavior.stdout)
      child.close(behavior.code === undefined ? 0 : behavior.code)
    })
    return child
  }
  const child = new FakeChild({ closeOnKill: true })
  spawner.shells.push({ path, args, options, child })
  queueMicrotask(() => {
    const result = spawner.pathResult
    if (result.hang) return
    if (result.output.length > 0) child.emitStdout(result.output)
    child.close(result.code)
  })
  return child
}
