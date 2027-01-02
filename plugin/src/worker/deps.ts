// The real pieces outside the plugin: time, timers, spawning, loopback HTTP, files and pbcopy.

import { spawn as nodeSpawn } from 'node:child_process'
import {
  accessSync,
  constants,
  lstatSync,
  mkdirSync,
  readFileSync,
  statSync,
  writeFileSync
} from 'node:fs'
import { realHttp, realStream } from './http.ts'

export { realHttp, realStream } from './http.ts'

export type Clock = { now(): number; setTimer(run: () => void, ms: number): () => void }

export type SpawnOptions = { stdio: 'pipe'; shell: false; env: Record<string, string | undefined> }

export type WritableLike = {
  write(chunk: string): void
  end(): void
  on(event: string, listener: (...args: any[]) => void): void
}

export type ReadableLike = {
  setEncoding?(encoding: string): void
  on(event: string, listener: (...args: any[]) => void): void
}

export type ChildLike = {
  stdin: WritableLike
  stdout: ReadableLike
  stderr: ReadableLike
  on(event: string, listener: (...args: any[]) => void): void
  kill(signal?: string): void
  pid?: number
}

export type Spawn = (command: string, args: string[], options: SpawnOptions) => ChildLike

export type HttpOutcome =
  | { kind: 'response'; status: number; body: string }
  | { kind: 'too_large' }
  | { kind: 'error' }

export type HttpCall = {
  port: number
  method: string
  path: string
  headers: Record<string, string>
  body: string | null
  maxBytes: number
  onDone: (outcome: HttpOutcome) => void
}

export type Http = (call: HttpCall) => { abort(): void }

export type StreamCall = {
  port: number
  method: string
  path: string
  headers: Record<string, string>
  body: string | null
  onHead: (status: number) => void
  onData: (bytes: Uint8Array) => void
  onEnd: () => void
}

export type Stream = (call: StreamCall) => { abort(): void }

export type FileKind = 'missing' | 'file' | 'dir' | 'symlink' | 'other'

export type Files = {
  lstat(path: string): FileKind
  isExecutableFile(path: string): boolean
  identity(path: string): string | null
  mkdir(path: string): boolean
  read(path: string): string | null
  write(path: string, content: string): boolean
}

export type Clipboard = { copy(text: string): Promise<boolean> }

export type Deps = {
  clock: Clock
  spawn: Spawn
  http: Http
  stream: Stream
  files: Files
  clipboard: Clipboard
  env: Record<string, string | undefined>
}

export const realClock: Clock = {
  now: () => Date.now(),
  setTimer: (run, ms) => {
    const timer = setTimeout(run, ms)
    return () => clearTimeout(timer)
  }
}

export const realSpawn: Spawn = (command, args, options) => {
  const child = nodeSpawn(command, args, options)
  child.stdout?.setEncoding('utf8')
  child.stderr?.setEncoding('utf8')
  child.stdin?.on('error', () => {})
  return {
    stdin: child.stdin!,
    stdout: child.stdout!,
    stderr: child.stderr!,
    on: (event, listener) => void child.on(event, listener),
    kill: (signal) => void child.kill(signal),
    pid: child.pid
  }
}

const tryFile = <T,>(run: () => T, fallback: T): T => {
  try {
    return run()
  } catch {
    return fallback
  }
}

export const realFiles: Files = {
  lstat: (path) =>
    tryFile<FileKind>(() => {
      const stat = lstatSync(path)
      if (stat.isSymbolicLink()) return 'symlink'
      if (stat.isFile()) return 'file'
      if (stat.isDirectory()) return 'dir'
      return 'other'
    }, 'missing'),
  isExecutableFile: (path) =>
    tryFile(() => {
      if (!statSync(path).isFile()) return false
      accessSync(path, constants.X_OK)
      return true
    }, false),
  identity: (path) =>
    tryFile(() => {
      const stat = statSync(path)
      return `${stat.dev}:${stat.ino}:${stat.size}:${stat.mtimeMs}`
    }, null),
  mkdir: (path) => tryFile(() => (mkdirSync(path), true), false),
  read: (path) => tryFile(() => readFileSync(path, 'utf8'), null),
  write: (path, content) =>
    tryFile(() => (writeFileSync(path, content, { encoding: 'utf8' }), true), false)
}

export const realClipboard: Clipboard = {
  copy(text) {
    return new Promise<boolean>((resolve) => {
      let done = false
      let timer: number | undefined
      const finish = (ok: boolean): void => {
        if (done) return
        done = true
        if (timer !== undefined) clearTimeout(timer)
        resolve(ok)
      }
      let child: ChildLike
      try {
        child = realSpawn('/usr/bin/pbcopy', [], { stdio: 'pipe', shell: false, env: process.env })
      } catch {
        resolve(false)
        return
      }
      timer = setTimeout(() => {
        try {
          child.kill('SIGTERM')
        } catch {
          // already gone
        }
        finish(false)
      }, 5_000)
      child.stdout.on('data', () => {})
      child.stderr.on('data', () => {})
      child.on('error', () => finish(false))
      child.on('close', (code: unknown) => finish(code === 0))
      try {
        child.stdin.write(text)
        child.stdin.end()
      } catch {
        finish(false)
      }
    })
  }
}

export function realDeps(overrides: Partial<Deps> = {}): Deps {
  return {
    clock: realClock,
    spawn: realSpawn,
    http: realHttp,
    stream: realStream,
    files: realFiles,
    clipboard: realClipboard,
    env: { ...process.env },
    ...overrides
  }
}
