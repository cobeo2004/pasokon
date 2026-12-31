// Where the pasokon binary is, and the check that agents can find it on PATH.

import type { Deps } from '../deps.ts'

const FALLBACKS = ['/.cargo/bin', '/.local/bin']

const joinPath = (dir: string, name: string): string => `${dir.replace(/\/+$/, '')}/${name}`

/** Directories to look in, in order: absolute PATH folders, then the usual install folders. */
export function searchFolders(env: Record<string, string | undefined>): string[] {
  const folders: string[] = []
  for (const folder of (env.PATH ?? '').split(':')) {
    if (folder.startsWith('/')) folders.push(folder)
  }
  const home = env.HOME
  if (home && home.startsWith('/')) {
    for (const suffix of FALLBACKS) folders.push(`${home.replace(/\/+$/, '')}${suffix}`)
  }
  folders.push('/opt/homebrew/bin', '/usr/local/bin')
  return [...new Set(folders)]
}

/** The first existing executable file named pasokon, or null. */
export function findSidecar(deps: Deps): string | null {
  for (const folder of searchFolders(deps.env)) {
    const candidate = joinPath(folder, 'pasokon')
    if (deps.files.isExecutableFile(candidate)) return candidate
  }
  return null
}

export const PATH_CHECK_TIMEOUT_MS = 5_000

/** Runs `$SHELL -lc 'command -v pasokon'` with a 5 s limit. */
export function checkPathCommand(deps: Deps): Promise<boolean> {
  return new Promise<boolean>((resolve) => {
    let settled = false
    let cancel: () => void = () => {}
    const finish = (ok: boolean): void => {
      if (settled) return
      settled = true
      cancel()
      resolve(ok)
    }
    const named = deps.env.SHELL
    const shell = named && named.startsWith('/') ? named : '/bin/sh'
    let child
    try {
      child = deps.spawn(shell, ['-lc', 'command -v pasokon'], {
        stdio: 'pipe',
        shell: false,
        env: deps.env
      })
    } catch {
      resolve(false)
      return
    }
    let output = ''
    child.stdout.on('data', (chunk: unknown) => {
      output += String(chunk)
    })
    child.stderr.on('data', () => {})
    child.on('error', () => finish(false))
    child.on('close', (code: unknown) => finish(code === 0 && output.trim().length > 0))
    cancel = deps.clock.setTimer(() => {
      try {
        child.kill('SIGTERM')
      } catch {
        // already gone
      }
      finish(false)
    }, PATH_CHECK_TIMEOUT_MS)
    if (settled) cancel()
    try {
      child.stdin.end()
    } catch {
      // the shell may have ended already
    }
  })
}
