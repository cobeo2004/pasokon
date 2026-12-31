import { assert, mockHost, mountWorker, test } from 'orca/testing'
import { spawn } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import type { OrcaWorkerApi } from 'orca/worker'
import type { Frame, InputEvent } from '../protocol.ts'
import { realDeps } from './deps.ts'
import activate, { deactivate } from './main.ts'

const sleep = (ms: number): Promise<void> => new Promise((resolve) => setTimeout(resolve, ms))

/** The person's home, even when a test runner gives the process a private HOME. */
function userHome(): string | undefined {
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

function runDocker(args: string[], env: Record<string, string | undefined>): Promise<{ code: number | null }> {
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

async function dockerContextHost(): Promise<string | null> {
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

async function waitFor<T>(what: string, run: () => Promise<T> | T, ok: (value: T) => boolean, ms: number): Promise<T> {
  const deadline = Date.now() + ms
  for (;;) {
    const value = await run()
    if (ok(value)) return value
    if (Date.now() >= deadline) throw new Error(`timed out waiting for ${what}`)
    await sleep(200)
  }
}

test('the live viewer streams a tab, takes input, hands back, goes idle, pauses and deletes', async () => {
  const binary = process.env.PASOKON_BIN
  if (!binary || process.env.PASOKON_LIVE !== '1') return
  const home = mkdtempSync(join(tmpdir(), 'pasokon-live-viewer-'))
  const bin = join(home, 'bin')
  mkdirSync(bin)
  symlinkSync(binary, join(bin, 'pasokon'))
  const dockerHost = await dockerContextHost()
  const env: Record<string, string | undefined> = {
    ...process.env,
    HOME: home,
    PATH: `${bin}:${process.env.PATH ?? '/usr/bin:/bin'}`,
    SHELL: process.env.SHELL ?? '/bin/sh'
  }
  const hostValue = process.env.DOCKER_HOST ?? dockerHost
  if (hostValue) env.DOCKER_HOST = hostValue
  const host = mockHost({
    capabilities: ['workspace:read', 'workspace:write', 'notifications:show', 'settings:own'],
    settings: { idleSuspendMinutes: 30 },
    results: {
      'workspace.list': { workspaces: [], truncated: false },
      'notifications.show': { delivered: true },
      'statusBar.update': { ok: true }
    }
  })
  const worker = await mountWorker(
    { default: (orca: OrcaWorkerApi) => activate(orca, realDeps({ env })), deactivate: () => deactivate() },
    {
      host,
      events: ['workspace.created', 'workspace.removed', 'workspace.changed'],
      hooks: [{ event: 'agent.launch.before', onError: 'pass' }]
    }
  )
  let spaceId: string | null = null
  try {
    const snapshot = await waitFor('the daemon ready', () => worker.request('state.get'), (next) => {
      const sidecar = next.health.checks.find((check) => check.id === 'sidecar')
      const docker = next.health.checks.find((check) => check.id === 'docker')
      if (sidecar?.status === 'failed' || docker?.status === 'failed') {
        throw new Error(`health: ${JSON.stringify(next.health)} logs: ${worker.logs.join(' | ')}`)
      }
      return sidecar?.status === 'ok' && docker?.status !== 'checking'
    }, 30_000)
    assert.equal(snapshot.health.state, 'ok', JSON.stringify(snapshot.health))

    const created = await worker.request('space.create', {
      name: `B5b Live ${Date.now()}`, workspaceId: null, source: { kind: 'docker' }
    })
    assert.ok(created.ok, JSON.stringify(created))
    const id = created.value.spaceId
    spaceId = id
    await waitFor('the computer running', () => worker.request('state.get'), (next) => {
      const space = next.spaces.find((candidate) => candidate.id === id)
      if (space?.status.kind === 'failed') throw new Error(space.status.message)
      return space?.status.kind === 'running'
    }, 240_000)

    const opened = await worker.request('viewer.open', {
      spaceId: id, profile: 'tab', codecs: ['h264', 'jpeg'], takeOver: true
    })
    assert.ok(opened.ok, JSON.stringify(opened))
    const viewerId = opened.value.viewerId
    let lastBeat = 0
    const beat = async (): Promise<void> => {
      lastBeat = Date.now()
      await worker.request('viewer.heartbeat', { viewerId, lastSeq: 0, needKey: false })
    }
    const framesSince = (from: number): Frame[] =>
      worker.posts.slice(from)
        .filter((post) => post.event === 'viewer.frame')
        .map((post) => post.payload as Frame)
        .filter((frame) => frame.viewerId === viewerId)
    await beat()
    let from = worker.posts.length
    await waitFor('a key frame', async () => {
      if (Date.now() - lastBeat > 1500) await beat()
      return framesSince(from).find((frame) => frame.key && frame.codec === 'h264') ?? null
    }, (key) => key !== null, 40_000)
    from = worker.posts.length
    const countStart = Date.now()
    let counted = 0
    let width = 0
    let height = 0
    while (Date.now() - countStart < 5_000) {
      if (Date.now() - lastBeat > 1500) await beat()
      const seen = framesSince(from)
      counted = seen.length
      for (const item of seen) {
        width = Math.max(width, item.width)
        height = Math.max(height, item.height)
      }
      await sleep(100)
    }
    console.log(`live viewer: tab ${width}x${height} ${(counted / 5).toFixed(1)} fps`)
    assert.ok(counted > 0, 'no frames in 5 s')

    const taken = await worker.request('lease.take', { spaceId: id })
    assert.ok(taken.ok, JSON.stringify(taken))
    const epoch = taken.value.lease.epoch
    const sendInput = async (events: InputEvent[]): Promise<void> => {
      const answer = await worker.request('viewer.input', { viewerId, epoch, events })
      assert.ok(answer.ok, JSON.stringify(answer))
    }
    await beat()
    await sendInput([
      { kind: 'move', x: 0.5, y: 0.5, mods: [] },
      { kind: 'button', button: 'left', down: true, x: 0.5, y: 0.5, mods: [] },
      { kind: 'button', button: 'left', down: false, x: 0.5, y: 0.5, mods: [] }
    ])
    const typed: InputEvent[] = []
    for (const character of 'echo hi') {
      const code = character === ' ' ? 'Space' : `Key${character.toUpperCase()}`
      typed.push({ kind: 'key', key: character, code, down: true, repeat: false, mods: [] })
      typed.push({ kind: 'key', key: character, code, down: false, repeat: false, mods: [] })
    }
    await sendInput(typed)

    const handed = await worker.request('lease.handBack', { spaceId: id, epoch, note: '' })
    assert.ok(handed.ok, JSON.stringify(handed))
    const stale = await worker.request('viewer.input', {
      viewerId, epoch, events: [{ kind: 'move', x: 0.5, y: 0.5, mods: [] }]
    })
    assert.equal(!stale.ok && stale.error.code, 'stale_lease', JSON.stringify(stale))

    const beforeIdle = worker.posts.length
    const profile = await worker.request('viewer.setProfile', { viewerId, profile: 'idle' })
    assert.ok(profile.ok, JSON.stringify(profile))
    const jpeg = await waitFor('an idle JPEG', async () => {
      if (Date.now() - lastBeat > 1500) await beat()
      return framesSince(beforeIdle).find((frame) => frame.codec === 'jpeg') ?? null
    }, (frame) => frame !== null, 15_000)
    assert.ok(jpeg)
    assert.equal(jpeg.codec, 'jpeg')

    const paused = await worker.request('space.run', { spaceId: id, op: 'suspend' })
    assert.ok(paused.ok, JSON.stringify(paused))
    const ended = await waitFor('space_stopped', async () => {
      if (Date.now() - lastBeat > 1500) await beat().catch(() => {})
      return worker.posts
        .filter((post) => post.event === 'viewer.ended')
        .map((post) => post.payload as { viewerId: string; why: string })
        .find((event) => event.viewerId === viewerId && event.why === 'space_stopped') ?? null
    }, (event) => event !== null, 30_000)
    assert.ok(ended)
    assert.equal(ended.why, 'space_stopped')

    const deleted = await worker.request('space.run', { spaceId: id, op: 'delete' })
    assert.ok(deleted.ok, JSON.stringify(deleted))
    await waitFor('the computer deleted', () => worker.request('state.get'),
      (next) => !next.spaces.some((space) => space.id === id), 60_000)
    await waitFor('the container gone', () => runDocker(['inspect', `pasokon-${id}`], env),
      (result) => result.code !== 0, 60_000)
    spaceId = null
  } finally {
    if (spaceId) {
      try {
        const state = await worker.request('state.get')
        if (state.spaces.some((space) => space.id === spaceId)) {
          await worker.request('space.run', { spaceId, op: 'delete' })
          await waitFor('cleanup delete', () => worker.request('state.get'),
            (next) => !next.spaces.some((space) => space.id === spaceId), 60_000).catch(() => {})
        }
        await waitFor('cleanup container', () => runDocker(['inspect', `pasokon-${spaceId}`], env),
          (result) => result.code !== 0, 60_000).catch(() => {})
      } catch {
        // best effort; the computer is named only by this test
      }
    }
    await worker.deactivate().catch(() => {})
    await deactivate().catch(() => {})
    rmSync(home, { recursive: true, force: true })
  }
})
