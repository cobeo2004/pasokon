// The real pieces outside the plugin: time, timers, spawning, loopback HTTP, files and pbcopy.

import { spawn as nodeSpawn } from 'node:child_process'
import { request as nodeRequest } from 'node:http'
import {
  accessSync,
  constants,
  lstatSync,
  mkdirSync,
  readFileSync,
  statSync,
  writeFileSync
} from 'node:fs'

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

export type FileKind = 'missing' | 'file' | 'dir' | 'symlink' | 'other'

export type Files = {
  lstat(path: string): FileKind
  isExecutableFile(path: string): boolean
  mkdir(path: string): boolean
  read(path: string): string | null
  write(path: string, content: string): boolean
}

export type Clipboard = { copy(text: string): Promise<boolean> }

export type Deps = {
  clock: Clock
  spawn: Spawn
  http: Http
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

export const realHttp: Http = (call) => {
  let settled = false
  const finish = (outcome: HttpOutcome): void => {
    if (settled) return
    settled = true
    call.onDone(outcome)
  }
  let request: ReturnType<typeof nodeRequest>
  try {
    request = nodeRequest(
      {
        host: '127.0.0.1',
        port: call.port,
        path: call.path,
        method: call.method,
        headers: call.headers,
        agent: false
      },
      (res) => {
        res.setEncoding('utf8')
        let body = ''
        let bytes = 0
        const encoder = new TextEncoder()
        res.on('data', (chunk: string) => {
          if (settled) return
          bytes += encoder.encode(String(chunk)).length
          if (bytes > call.maxBytes) {
            finish({ kind: 'too_large' })
            res.destroy()
            request.destroy()
            return
          }
          body += String(chunk)
        })
        res.on('end', () => finish({ kind: 'response', status: res.statusCode ?? 0, body }))
        res.on('aborted', () => finish({ kind: 'error' }))
        res.on('error', () => finish({ kind: 'error' }))
      }
    )
  } catch {
    queueMicrotask(() => finish({ kind: 'error' }))
    return { abort() {} }
  }
  request.on('error', () => finish({ kind: 'error' }))
  if (call.body !== null) {
    try {
      request.write(call.body)
    } catch {
      finish({ kind: 'error' })
    }
  }
  request.end()
  return {
    abort: () => {
      try {
        request.destroy()
      } catch {
        // already gone
      }
    }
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
    files: realFiles,
    clipboard: realClipboard,
    env: { ...process.env },
    ...overrides
  }
}
