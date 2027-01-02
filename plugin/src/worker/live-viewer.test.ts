import { assert, mockHost, mountWorker, test } from 'orca/testing'
import { spawn } from 'node:child_process'
import { mkdirSync, mkdtempSync, rmSync, symlinkSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import type { OrcaWorkerApi } from 'orca/worker'
import type { Frame, InputEvent } from '../protocol.ts'
import { realDeps } from './deps.ts'
import { dockerContextHost, runDocker } from './testing/live-env.ts'
import { keyedWorker } from './testing/rig.ts'
import activate, { deactivate } from './main.ts'

const sleep = (ms: number): Promise<void> => new Promise((resolve) => setTimeout(resolve, ms))

async function waitFor<T>(what: string, run: () => Promise<T> | T, ok: (value: T) => boolean, ms: number): Promise<T> {
  const deadline = Date.now() + ms
  for (;;) {
    const value = await run()
    if (ok(value)) return value
    if (Date.now() >= deadline) throw new Error(`timed out waiting for ${what}`)
    await sleep(200)
  }
}

function spawnExec(binary: string, spaceId: string, command: string, env: Record<string, string | undefined>) {
  const child = spawn(binary, ['--space', spaceId, 'exec', command], { stdio: 'pipe', shell: false, env })
  let output = ''
  child.stdout?.on('data', (chunk: unknown) => { output += String(chunk) })
  child.stderr?.on('data', (chunk: unknown) => { output += String(chunk) })
  const closed = new Promise<number | null>((resolve) => {
    child.on('error', () => resolve(null))
    child.on('close', (code: unknown) => resolve(typeof code === 'number' ? code : null))
  })
  return { child, closed, output: () => output }
}

const MOVE_LOOP = `for i in $(seq 1 500); do xdotool search --name 'CUA Fixture Form' windowmove $((150 + (i*13)%500)) $((120 + (i*7)%300)) 2>/dev/null; sleep 0.03; done`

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
    capabilities: ['workspace:read', 'workspace:write', 'notifications:show', 'settings:own', 'secrets:own'],
    settings: { idleSuspendMinutes: 30, mcpMode: 'codemode' },
    results: {
      'workspace.list': { workspaces: [], truncated: false },
      'notifications.show': { delivered: true },
      'statusBar.update': { ok: true }
    }
  })
  const mounted = await mountWorker(
    { default: (orca: OrcaWorkerApi) => activate(orca, realDeps({ env })), deactivate: () => deactivate() },
    {
      host,
      events: ['workspace.created', 'workspace.removed', 'workspace.changed'],
      hooks: [{ event: 'agent.launch.before', onError: 'pass' }]
    }
  )
  const worker = keyedWorker(mounted, host)
  let spaceId: string | null = null
  let mover: ReturnType<typeof spawnExec> | null = null
  const stopMover = async (): Promise<void> => {
    if (!mover) return
    try { mover.child.kill('SIGTERM') } catch { /* already gone */ }
    await Promise.race([mover.closed, sleep(1000)])
    mover = null
  }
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
    const fixture = spawnExec(binary, id, 'cua-fixtures start form', env)
    assert.equal(await fixture.closed, 0, `fixture start failed: ${fixture.output()}`)
    mover = spawnExec(binary, id, MOVE_LOOP, env)
    await sleep(300)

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
    let prevAt = countStart
    let longestGap = 0
    while (Date.now() - countStart < 12_000) {
      if (Date.now() - lastBeat > 1500) await beat()
      const seen = worker.posts.slice(from)
      for (const post of seen) {
        if (post.event !== 'viewer.frame') continue
        const item = post.payload as Frame
        if (item.viewerId !== viewerId) continue
        const at = Date.now()
        longestGap = Math.max(longestGap, at - prevAt)
        prevAt = at
        counted += 1
        width = Math.max(width, item.width)
        height = Math.max(height, item.height)
      }
      from = worker.posts.length
      await sleep(50)
    }
    const rate = counted / 12
    console.log(`live viewer: tab ${width}x${height} ${rate.toFixed(1)} fps, longest gap ${(longestGap / 1000).toFixed(2)} s`)
    assert.ok(rate >= 10, `tab frame rate too low: ${rate.toFixed(1)}`)
    assert.ok(longestGap <= 2_000, `longest gap too long: ${longestGap} ms`)
    await stopMover()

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
    await stopMover()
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
