// Helpers for the live Docker tests: the person's home, Docker host and a container probe.

import { spawn } from 'node:child_process'
import { existsSync, readFileSync } from 'node:fs'

/** The person's home, even when a test runner gives the process a private HOME. */
export function userHome(): string | undefined {
  const user = process.env.USER ?? process.env.LOGNAME
  if (!user) return process.env.HOME
  try {
    const line = readFileSync('/etc/passwd', 'utf8').split('\n').find((entry) => entry.startsWith(`${user}:`))
    const home = line?.split(':')[5]
    if (home) return home
  } catch {
    // no passwd file
  }
  return [`/Users/${user}`, `/home/${user}`].find((path) => existsSync(path)) ?? process.env.HOME
}

export function runDocker(args: string[], env: Record<string, string | undefined>): Promise<{ code: number | null }> {
  return new Promise((resolve) => {
    let done = false
    const finish = (code: number | null): void => { if (done) return; done = true; resolve({ code }) }
    try {
      const child = spawn('docker', args, { stdio: 'pipe', shell: false, env })
      child.stdout?.on('data', () => {})
      child.stderr?.on('data', () => {})
      child.on('error', () => finish(null))
      child.on('close', (code: unknown) => finish(typeof code === 'number' ? code : null))
    } catch {
      finish(null)
    }
  })
}

export function dockerContextHost(): Promise<string | null> {
  const home = userHome()
  const env = home ? { ...process.env, HOME: home } : process.env
  return new Promise((resolve) => {
    let out = ''
    let done = false
    const finish = (value: string | null): void => { if (done) return; done = true; resolve(value) }
    try {
      const child = spawn('docker', ['context', 'inspect', '--format', '{{.Endpoints.docker.Host}}'], {
        stdio: 'pipe', shell: false, env
      })
      child.stdout?.on('data', (chunk: unknown) => { out += String(chunk) })
      child.stderr?.on('data', () => {})
      child.on('error', () => finish(null))
      child.on('close', (code: unknown) => finish(code === 0 ? out.trim() || null : null))
    } catch {
      finish(null)
    }
  })
}
