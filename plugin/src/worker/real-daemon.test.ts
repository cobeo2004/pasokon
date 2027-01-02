import { assert, mockHost, mountWorker, test } from 'orca/testing'
import { mkdirSync, mkdtempSync, rmSync, symlinkSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import type { OrcaWorkerApi } from 'orca/worker'
import { realDeps } from './deps.ts'
import activate, { deactivate } from './main.ts'
import { PAGE_KEY_SECRET, type Result, type Snapshot } from '../protocol.ts'
import { until } from './testing/rig.ts'

test('the real daemon starts with the copy limits, answers state.get and project answers no computer', async () => {
  const binary = process.env.PASOKON_BIN
  if (!binary) return
  const home = mkdtempSync(join(tmpdir(), 'pasokon-real-home-'))
  const bin = join(home, 'bin')
  mkdirSync(bin)
  symlinkSync(binary, join(bin, 'pasokon'))
  const host = mockHost({
    capabilities: ['workspace:read', 'workspace:write', 'notifications:show', 'settings:own', 'secrets:own'],
    settings: {
      idleSuspendMinutes: 30,
      mcpMode: 'codemode',
      syncMaxMegabytes: 12,
      syncMaxFiles: 34
    },
    results: {
      'workspace.list': { workspaces: [], truncated: false },
      'notifications.show': { delivered: true },
      'statusBar.update': { ok: true },
      'secrets.protection': { status: 'os-keyring' }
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
    assert.equal(snapshot.spaces.length, 0, 'this test has no computer')
    assert.ok(Array.isArray(snapshot.orphans))
    assert.deepEqual(
      snapshot.health.checks.map((check) => check.id),
      ['orca', 'sidecar', 'docker', 'path']
    )
    const pageKey = await until(
      () => host.data().secrets[PAGE_KEY_SECRET],
      (value) => typeof value === 'string'
    )
    assert.equal(typeof pageKey, 'string')
    const ask = worker.request as unknown as (name: string, input: unknown) => Promise<Result<unknown>>
    const spaceId = '0123456789abcdef'
    for (const [name, input] of [
      ['project.run', { spaceId, op: 'stop', workspaceId: null, pageKey }],
      ['project.output', { spaceId, pageKey }],
      ['project.port', { spaceId, port: null, pageKey }]
    ] as const) {
      const answer = await ask(name, input)
      assert.equal(answer.ok, false, name)
      assert.equal(!answer.ok && answer.error.code, 'space_not_found', name)
      assert.equal(!answer.ok && answer.error.message, 'Space not found.', name)
    }
  } finally {
    await worker.deactivate()
    await deactivate()
    rmSync(home, { recursive: true, force: true })
  }
})
