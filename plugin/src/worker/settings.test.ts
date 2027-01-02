import { afterEach, assert, test } from 'orca/testing'
import type { OrcaWorkerApi } from 'orca/worker'
import type { Snapshot } from '../protocol.ts'
import { fakeClock } from '../ui/testing/fake-clock.ts'
import { realDeps, type Deps } from './deps.ts'
import activate, { deactivate } from './main.ts'
import {
  DEFAULT_SETTINGS,
  DEFAULT_MCP_MODE,
  MCP_MODES,
  normalizeIdleMinutes,
  normalizeMcpMode,
  normalizeSyncFiles,
  normalizeSyncMegabytes,
  readSettings,
  settingsBody,
  watchSettings
} from './settings.ts'
import { WORKER_VERSION } from './sidecar/supervisor.ts'
import { createFakeDaemon } from './testing/fake-daemon.ts'
import { createFakeSpawner } from './testing/fake-spawn.ts'
import { until } from './testing/rig.ts'
import { daemonSnapshot, daemonSpace } from './testing/wire.ts'

function fakeOrca(initialSettings: Record<string, unknown>) {
  let settings = { ...initialSettings }
  const handlers = new Map<string, (input: unknown, context: unknown) => unknown>()
  const posts: { event: string; payload: unknown }[] = []
  const hostCalls: { method: string; params: unknown }[] = []
  const settingListeners = new Set<(change: { key: string }) => void>()
  const results: Record<string, unknown> = {
    'workspace.list': { workspaces: [], truncated: false },
    'notifications.show': { delivered: true },
    'statusBar.update': { ok: true }
  }
  const orca = {
    api: { major: 1, minor: 10 },
    commands: { register: () => ({ dispose() {} }) },
    events: { on: () => ({ dispose() {} }) },
    hooks: { on: () => ({ dispose() {} }) },
    host: {
      call: async (method: string, params: unknown) => {
        hostCalls.push({ method, params })
        if (!(method in results)) throw new Error(`missing ${method}`)
        return results[method]
      },
      has: () => true
    },
    panels: {
      handle: (name: string, handler: (input: unknown, context: unknown) => unknown) => {
        handlers.set(name, handler)
        return { dispose() {} }
      },
      post: (event: string, payload: unknown) => posts.push({ event, payload })
    },
    settings: {
      get: async (key?: string) => (key === undefined ? settings : settings[key]),
      set: async () => {},
      onDidChange: (listener: (change: { key: string }) => void) => {
        settingListeners.add(listener)
        return { dispose: () => settingListeners.delete(listener) }
      }
    },
    secrets: { get: async () => null, set: async () => {}, delete: async () => {} },
    grantedCapabilities: [],
    log: () => {}
  } as unknown as OrcaWorkerApi
  return {
    orca,
    handlers,
    posts,
    hostCalls,
    state: async (): Promise<Snapshot> => {
      const reply = await handlers.get('state.get')!(undefined, {})
      return reply as Snapshot
    },
    changeSetting(key: string, value: unknown) {
      settings = { ...settings, [key]: value }
      for (const listener of settingListeners) listener({ key })
    }
  }
}

afterEach(async () => {
  await deactivate()
})

test('the idle setting normalizes to a whole number from 1 up, otherwise 30', async () => {
  assert.equal(normalizeIdleMinutes(1), 1)
  assert.equal(normalizeIdleMinutes(45), 45)
  for (const bad of [0, -1, 1.5, NaN, Infinity, '5', null, undefined, {}]) {
    assert.equal(normalizeIdleMinutes(bad), 30, String(bad))
  }
})

test('the two copy settings normalize like the idle minutes', () => {
  for (const bad of [0, -1, 1.5, NaN, Infinity, '5', null, undefined, {}]) {
    assert.equal(normalizeSyncMegabytes(bad), 100, String(bad))
    assert.equal(normalizeSyncFiles(bad), 5000, String(bad))
  }
  assert.equal(normalizeSyncMegabytes(1), 1)
  assert.equal(normalizeSyncMegabytes(1024), 1024)
  assert.equal(normalizeSyncMegabytes(1025), 1024)
  assert.equal(normalizeSyncMegabytes(5000), 1024)
  assert.equal(normalizeSyncFiles(1), 1)
  assert.equal(normalizeSyncFiles(50000), 50000)
  assert.equal(normalizeSyncFiles(50001), 50000)
})

test('the settings body maps megabytes to bytes and carries all four fields', () => {
  assert.deepEqual(DEFAULT_SETTINGS, {
    idleSuspendMinutes: 30,
    mcpMode: 'codemode',
    syncMaxMegabytes: 100,
    syncMaxFiles: 5000
  })
  assert.deepEqual(settingsBody(DEFAULT_SETTINGS), {
    idleSuspendMinutes: 30,
    mcpMode: 'codemode',
    syncMaxBytes: 104_857_600,
    syncMaxFiles: 5000
  })
  assert.equal(
    settingsBody({ ...DEFAULT_SETTINGS, syncMaxMegabytes: 1 }).syncMaxBytes,
    1_048_576
  )
  assert.equal(
    settingsBody({ ...DEFAULT_SETTINGS, syncMaxMegabytes: 1024 }).syncMaxBytes,
    1_073_741_824
  )
})

test('the mcp setting accepts only codemode and direct, otherwise codemode', () => {
  assert.deepEqual([...MCP_MODES], ['codemode', 'direct'])
  assert.equal(DEFAULT_MCP_MODE, 'codemode')
  assert.equal(normalizeMcpMode('codemode'), 'codemode')
  assert.equal(normalizeMcpMode('direct'), 'direct')
  for (const bad of ['', 'Direct', 'all', 'codemode ', 1, true, null, undefined, {}]) {
    assert.equal(normalizeMcpMode(bad), 'codemode', String(bad))
  }
})

test('reading the setting falls back to 30 when the host refuses it', async () => {
  const orca = {
    settings: {
      get: async () => {
        throw new Error('denied')
      }
    }
  } as unknown as OrcaWorkerApi
  assert.deepEqual(await readSettings(orca), {
    idleSuspendMinutes: 30,
    mcpMode: 'codemode',
    syncMaxMegabytes: 100,
    syncMaxFiles: 5000
  })
})

test('the settings watcher reports only real changes and ignores a failed read', async () => {
  let value: unknown = 30
  let listener: ((change: { key: string }) => void) | null = null
  const orca = {
    settings: {
      get: async (key: string) => {
        if (key !== 'idleSuspendMinutes') return undefined
        if (value instanceof Error) throw value
        return key === 'idleSuspendMinutes' ? value : undefined
      },
      onDidChange: (next: (change: { key: string }) => void) => {
        listener = next
        return { dispose: () => (listener = null) }
      }
    }
  } as unknown as OrcaWorkerApi
  const seen: number[] = []
  const setting = watchSettings(
    orca,
    { idleSuspendMinutes: 30, mcpMode: 'codemode', syncMaxMegabytes: 100, syncMaxFiles: 5000 },
    (settings) => seen.push(settings.idleSuspendMinutes)
  )
  value = 30
  listener!({ key: 'idleSuspendMinutes' })
  await Promise.resolve()
  assert.deepEqual(seen, [])
  value = 12
  listener!({ key: 'idleSuspendMinutes' })
  await until(() => seen.length, (count) => count >= 1)
  assert.deepEqual(seen, [12])
  assert.equal(setting.settings().idleSuspendMinutes, 12)
  value = 'nope'
  listener!({ key: 'idleSuspendMinutes' })
  await until(() => seen.length, (count) => count >= 2)
  assert.deepEqual(seen, [12, 30])
  setting.stop()
  listener = null
})

test('the settings watcher reads only the changed setting again', async () => {
  let values: Record<string, unknown> = {
    idleSuspendMinutes: 30,
    mcpMode: 'codemode',
    syncMaxMegabytes: 100,
    syncMaxFiles: 5000
  }
  const gets: string[] = []
  let listener: ((change: { key: string }) => void) | null = null
  const orca = {
    settings: {
      get: async (key: string) => {
        gets.push(key)
        return values[key]
      },
      onDidChange: (next: (change: { key: string }) => void) => {
        listener = next
        return { dispose: () => (listener = null) }
      }
    }
  } as unknown as OrcaWorkerApi
  const seen: unknown[] = []
  const watcher = watchSettings(
    orca,
    { idleSuspendMinutes: 30, mcpMode: 'codemode', syncMaxMegabytes: 100, syncMaxFiles: 5000 },
    (settings) => seen.push(settings)
  )
  values = { ...values, mcpMode: 'direct' }
  listener!({ key: 'mcpMode' })
  await until(() => seen.length, (count) => count >= 1)
  assert.deepEqual(gets, ['mcpMode'])
  values = { ...values, idleSuspendMinutes: 45 }
  listener!({ key: 'idleSuspendMinutes' })
  await until(() => seen.length, (count) => count >= 2)
  assert.deepEqual(gets, ['mcpMode', 'idleSuspendMinutes'])
  values = { ...values, syncMaxMegabytes: 1024, syncMaxFiles: 7 }
  listener!({ key: 'syncMaxMegabytes' })
  await until(() => seen.length, (count) => count >= 3)
  listener!({ key: 'syncMaxFiles' })
  await until(() => seen.length, (count) => count >= 4)
  assert.deepEqual(gets, ['mcpMode', 'idleSuspendMinutes', 'syncMaxMegabytes', 'syncMaxFiles'])
  listener!({ key: 'somethingElse' })
  await new Promise<void>((resolve) => setImmediate(resolve))
  assert.deepEqual(gets, ['mcpMode', 'idleSuspendMinutes', 'syncMaxMegabytes', 'syncMaxFiles'])
  assert.deepEqual(watcher.settings(), {
    idleSuspendMinutes: 45,
    mcpMode: 'direct',
    syncMaxMegabytes: 1024,
    syncMaxFiles: 7
  })
  watcher.stop()
  listener = null
})

function workerDeps(spawner: ReturnType<typeof createFakeSpawner>): Deps {
  return {
    ...realDeps(),
    clock: fakeClock(1000),
    spawn: spawner.spawn,
    files: {
      ...realDeps().files,
      isExecutableFile: (path) => path === '/usr/local/bin/pasokon'
    },
    env: { HOME: '/home/test', PATH: '/usr/local/bin', SHELL: '/bin/zsh' }
  }
}

const INITIAL = {
  idleSuspendMinutes: 30,
  mcpMode: 'codemode',
  syncMaxMegabytes: 100,
  syncMaxFiles: 5000
}
const SETTINGS_LINE =
  '{"protocol":1,"settings":{"idleSuspendMinutes":30,"mcpMode":"codemode","syncMaxBytes":104857600,"syncMaxFiles":5000}}\n'

test('the worker starts the daemon with the setting and PUTs it when it changes', async () => {
  const daemon = await createFakeDaemon({
    snapshot: daemonSnapshot({ spaces: [daemonSpace('app')] })
  })
  const spawner = createFakeSpawner({
    ready: () => ({ port: daemon.port, token: daemon.token })
  })
  const deps = workerDeps(spawner)
  const fake = fakeOrca(INITIAL)
  await activate(fake.orca, deps)
  try {
    await until(() => fake.state(), (snapshot) => snapshot.health.state === 'ok')
    assert.deepEqual(spawner.children[0]!.settings, [SETTINGS_LINE])

    const puts = () =>
      daemon.requests.filter(
        (request) => request.method === 'PUT' && request.path === '/v1/operator/settings'
      )
    fake.changeSetting('idleSuspendMinutes', 45)
    await until(() => puts().length, (count) => count >= 1)
    assert.deepEqual(puts()[0]!.body, {
      idleSuspendMinutes: 45, mcpMode: 'codemode', syncMaxBytes: 104_857_600, syncMaxFiles: 5000
    })

    fake.changeSetting('idleSuspendMinutes', 0)
    await until(() => puts().length, (count) => count >= 2)
    assert.deepEqual(puts()[1]!.body, {
      idleSuspendMinutes: 30, mcpMode: 'codemode', syncMaxBytes: 104_857_600, syncMaxFiles: 5000
    })

    fake.changeSetting('idleSuspendMinutes', 'not a number')
    await new Promise<void>((resolve) => setImmediate(resolve))
    assert.equal(puts().length, 2, 'the same normalized value is not sent again')

    fake.changeSetting('mcpMode', 'direct')
    await until(() => puts().length, (count) => count >= 3)
    assert.deepEqual(puts()[2]!.body, {
      idleSuspendMinutes: 30, mcpMode: 'direct', syncMaxBytes: 104_857_600, syncMaxFiles: 5000
    })

    fake.changeSetting('idleSuspendMinutes', 60)
    await until(() => puts().length, (count) => count >= 4)
    assert.deepEqual(puts()[3]!.body, {
      idleSuspendMinutes: 60, mcpMode: 'direct', syncMaxBytes: 104_857_600, syncMaxFiles: 5000
    })

    fake.changeSetting('mcpMode', 'all')
    await until(() => puts().length, (count) => count >= 5)
    assert.deepEqual(puts()[4]!.body, {
      idleSuspendMinutes: 60, mcpMode: 'codemode', syncMaxBytes: 104_857_600, syncMaxFiles: 5000
    })

    fake.changeSetting('syncMaxMegabytes', 2)
    await until(() => puts().length, (count) => count >= 6)
    assert.deepEqual(puts()[5]!.body, {
      idleSuspendMinutes: 60, mcpMode: 'codemode', syncMaxBytes: 2_097_152, syncMaxFiles: 5000
    })

    fake.changeSetting('syncMaxFiles', 7)
    await until(() => puts().length, (count) => count >= 7)
    assert.deepEqual(puts()[6]!.body, {
      idleSuspendMinutes: 60, mcpMode: 'codemode', syncMaxBytes: 2_097_152, syncMaxFiles: 7
    })

    fake.changeSetting('syncMaxMegabytes', 2000)
    await until(() => puts().length, (count) => count >= 8)
    assert.deepEqual(puts()[7]!.body, {
      idleSuspendMinutes: 60, mcpMode: 'codemode', syncMaxBytes: 1_073_741_824, syncMaxFiles: 7
    })

    fake.changeSetting('syncMaxFiles', 999_999)
    await until(() => puts().length, (count) => count >= 9)
    assert.deepEqual(puts()[8]!.body, {
      idleSuspendMinutes: 60, mcpMode: 'codemode', syncMaxBytes: 1_073_741_824, syncMaxFiles: 50_000
    })

    for (const request of puts()) {
      assert.deepEqual(Object.keys(request.body as object).sort(), [
        'idleSuspendMinutes',
        'mcpMode',
        'syncMaxBytes',
        'syncMaxFiles'
      ])
    }
  } finally {
    await deactivate()
    await daemon.close()
  }
})

test('a wrong mcp mode is read as codemode when the worker starts', async () => {
  const daemon = await createFakeDaemon()
  const spawner = createFakeSpawner({
    ready: () => ({ port: daemon.port, token: daemon.token })
  })
  const fake = fakeOrca({ ...INITIAL, mcpMode: 'everything' })
  await activate(fake.orca, workerDeps(spawner))
  try {
    await until(() => fake.state(), (snapshot) => snapshot.health.state === 'ok')
    assert.deepEqual(spawner.children[0]!.settings, [SETTINGS_LINE])
  } finally {
    await deactivate()
    await daemon.close()
  }
})

test('changes before the daemon is ready are sent as the latest whole settings object', async () => {
  const daemon = await createFakeDaemon()
  const spawner = createFakeSpawner({
    ready: () => ({ port: daemon.port, token: daemon.token }),
    behavior: { kind: 'silent' }
  })
  const fake = fakeOrca(INITIAL)
  await activate(fake.orca, workerDeps(spawner))
  try {
    await until(() => spawner.children.length, (count) => count >= 1)
    assert.deepEqual(spawner.children[0]!.settings, [SETTINGS_LINE])
    const puts = () =>
      daemon.requests.filter(
        (request) => request.method === 'PUT' && request.path === '/v1/operator/settings'
      )
    fake.changeSetting('idleSuspendMinutes', 45)
    await new Promise<void>((resolve) => setImmediate(resolve))
    fake.changeSetting('mcpMode', 'direct')
    await new Promise<void>((resolve) => setImmediate(resolve))
    fake.changeSetting('idleSuspendMinutes', 50)
    await new Promise<void>((resolve) => setImmediate(resolve))
    fake.changeSetting('syncMaxMegabytes', 20)
    await new Promise<void>((resolve) => setImmediate(resolve))
    fake.changeSetting('syncMaxFiles', 800)
    await new Promise<void>((resolve) => setImmediate(resolve))
    assert.equal(puts().length, 0, 'nothing is sent before the daemon is ready')
    spawner.children[0]!.child.emitLine({
      ready: true,
      port: daemon.port,
      operatorToken: daemon.token,
      version: WORKER_VERSION,
      protocol: 1
    })
    await until(() => fake.state(), (snapshot) => snapshot.health.state === 'ok')
    await until(() => puts().length, (count) => count >= 1)
    assert.equal(puts().length, 1)
    assert.deepEqual(puts()[0]!.body, {
      idleSuspendMinutes: 50,
      mcpMode: 'direct',
      syncMaxBytes: 20_971_520,
      syncMaxFiles: 800
    })
  } finally {
    await deactivate()
    await daemon.close()
  }
})

test('an idle setting above what the daemon accepts becomes its maximum', () => {
  assert.equal(normalizeIdleMinutes(1440), 1440)
  assert.equal(normalizeIdleMinutes(1441), 1440)
  assert.equal(normalizeIdleMinutes(2000), 1440)
})
