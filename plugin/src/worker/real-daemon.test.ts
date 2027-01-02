import { assert, mockHost, mountWorker, test } from 'orca/testing'
import { mkdirSync, mkdtempSync, rmSync, symlinkSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import type { OrcaWorkerApi } from 'orca/worker'
import { realDeps } from './deps.ts'
import activate, { deactivate } from './main.ts'
import type { Snapshot } from '../protocol.ts'

test('the real pasokon daemon starts with a temporary HOME, answers state.get and stops', async () => {
  const binary = process.env.PASOKON_BIN
  if (!binary) return
  const home = mkdtempSync(join(tmpdir(), 'pasokon-real-home-'))
  const bin = join(home, 'bin')
  mkdirSync(bin)
  symlinkSync(binary, join(bin, 'pasokon'))
  const host = mockHost({
    capabilities: ['workspace:read', 'workspace:write', 'notifications:show', 'settings:own', 'secrets:own'],
    settings: { idleSuspendMinutes: 30, mcpMode: 'codemode' },
    results: {
      'workspace.list': { workspaces: [], truncated: false },
      'notifications.show': { delivered: true },
      'statusBar.update': { ok: true }
    }
  })
  const deps = realDeps({
    env: {
      ...process.env,
      HOME: home,
      PATH: `${bin}:${process.env.PATH ?? '/usr/bin:/bin'}`,
      SHELL: process.env.SHELL ?? '/bin/sh'
    }
  })
  const worker = await mountWorker(
    {
      default: (orca: OrcaWorkerApi) => activate(orca, deps),
      deactivate: () => deactivate()
    },
    {
      host,
      events: ['workspace.created', 'workspace.removed', 'workspace.changed'],
      hooks: [{ event: 'agent.launch.before', onError: 'pass' }]
    }
  )
  try {
    let snapshot: Snapshot | null = null
    const deadline = Date.now() + 30_000
    for (;;) {
      snapshot = await worker.request('state.get')
      const sidecar = snapshot.health.checks.find((check) => check.id === 'sidecar')
      const docker = snapshot.health.checks.find((check) => check.id === 'docker')
      if (sidecar?.status === 'ok' && docker?.status !== 'checking') break
      if (sidecar?.status === 'failed' || Date.now() > deadline) break
      await new Promise<void>((resolve) => setImmediate(resolve))
    }
    assert.ok(snapshot)
    const sidecar = snapshot.health.checks.find((check) => check.id === 'sidecar')
    assert.equal(sidecar?.status, 'ok', JSON.stringify({ health: snapshot.health, logs: worker.logs }))
    assert.equal(snapshot.protocol, 1)
    assert.ok(Array.isArray(snapshot.spaces))
    assert.ok(Array.isArray(snapshot.orphans))
    assert.deepEqual(
      snapshot.health.checks.map((check) => check.id),
      ['orca', 'sidecar', 'docker', 'path']
    )
  } finally {
    await worker.deactivate()
    await deactivate()
    rmSync(home, { recursive: true, force: true })
  }
})
