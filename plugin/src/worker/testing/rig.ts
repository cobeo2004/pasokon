// Test rigs: fake deps and a mounted worker over a fake daemon.

import type { JsonValue } from 'orca'
import { mockHost, mountWorker, type MockHost, type TestWorker } from 'orca/testing'
import type { OrcaWorkerApi } from 'orca/worker'
import { PAGE_KEY_SECRET } from '../../protocol.ts'
import { fakeClock } from '../../ui/testing/fake-clock.ts'
import type { KeylessWorker } from '../../ui/testing/keyless-worker.ts'
import { realFiles, realHttp, realStream, type Clipboard, type Deps, type Files, type Stream } from '../deps.ts'
import activate, { deactivate } from '../main.ts'
import { isRecord } from '../requests/input.ts'
import { isGuarded } from '../requests/page-guard.ts'
import { createFakeDaemon, type FakeDaemon, type FakeRequest } from './fake-daemon.ts'
import {
  createFakeSpawner,
  type FakeBehavior,
  type FakeDoctorBehavior,
  type FakeSpawner
} from './fake-spawn.ts'

export type { FakeBehavior, FakeDoctorBehavior, FakeSpawner } from './fake-spawn.ts'

export type FakeClipboard = Clipboard & { copied: string[]; ok: boolean }

export function createFakeClipboard(ok = true): FakeClipboard {
  const clipboard: FakeClipboard = {
    copied: [],
    ok,
    async copy(text: string) {
      clipboard.copied.push(text)
      return clipboard.ok
    }
  }
  return clipboard
}

export type Rig = {
  worker: KeylessWorker
  host: MockHost
  daemon: FakeDaemon
  clock: ReturnType<typeof fakeClock>
  spawner: FakeSpawner
  clipboard: FakeClipboard
  deps: Deps
  requests(): FakeRequest[]
  stop(): Promise<void>
}

export type StartOptions = {
  daemon?: FakeDaemon
  clockStart?: number
  env?: Record<string, string | undefined>
  files?: Files
  stream?: Stream
  workspaceList?: unknown
  settings?: Record<string, JsonValue>
  secrets?: Record<string, string>
  hostResults?: Record<string, unknown>
  spawner?: FakeSpawner
  spawnBehavior?: FakeBehavior
  doctorBehavior?: FakeDoctorBehavior
  clipboardOk?: boolean
  daemonToken?: string
  /** False: requests go as the test writes them. Otherwise one only a person may make carries the
   *  page key, as a page's does, unless the test gives it a `pageKey` of its own. */
  keyed?: boolean
}

/** The test host gives every caller the same panel id; map its contribution name to the panel id. */
function withPanelIds(orca: OrcaWorkerApi): OrcaWorkerApi {
  const handle = (name: string, run: (input: unknown, context: any) => unknown) =>
    orca.panels.handle(name as 'x', (input, context) =>
      run(input, { ...context, panel: { ...context.panel, id: context.panel.contributionId } })
    )
  return { ...orca, panels: { post: orca.panels.post, handle: handle as OrcaWorkerApi['panels']['handle'] } }
}

const DEFAULT_WORKSPACE_LIST = {
  workspaces: [
    {
      id: 'ws-local',
      kind: 'worktree',
      name: 'local',
      project: null,
      projectId: null,
      path: '/tmp/pasokon-ws',
      branch: null,
      hostId: null
    }
  ],
  truncated: false
}

/** `worker`, with the key in the store put into each request only a person may make. */
export function keyedWorker(worker: TestWorker, host: MockHost): KeylessWorker {
  const send = worker.request.bind(worker) as (name: string, ...rest: unknown[]) => Promise<unknown>
  const request = (name: string, ...rest: unknown[]) => {
    const pageKey = host.data().secrets[PAGE_KEY_SECRET]
    const [input, ...more] = rest
    const add = isGuarded(name) && isRecord(input) && !('pageKey' in input) && pageKey !== undefined
    return send(name, ...(add ? [{ ...input, pageKey }, ...more] : rest))
  }
  return Object.assign(worker, { request: request as TestWorker['request'] }) as KeylessWorker
}

export async function startWorker(options: StartOptions = {}): Promise<Rig> {
  const clock = fakeClock(options.clockStart ?? 1_000_000)
  const daemon =
    options.daemon ??
    (await createFakeDaemon(
      options.daemonToken !== undefined ? { token: options.daemonToken } : undefined
    ))
  const spawner =
    options.spawner ??
    createFakeSpawner({
      ready: () => ({ port: daemon.port, token: daemon.token }),
      behavior: options.spawnBehavior,
      doctorBehavior: options.doctorBehavior
    })
  const clipboard = createFakeClipboard(options.clipboardOk ?? true)
  const files: Files = options.files ?? {
    ...realFiles,
    isExecutableFile: (path) =>
      path === '/usr/local/bin/pasokon' || realFiles.isExecutableFile(path)
  }
  const deps: Deps = {
    clock,
    spawn: spawner.spawn,
    http: realHttp,
    stream: options.stream ?? realStream,
    files,
    clipboard,
    env: {
      HOME: '/home/test',
      PATH: '/usr/local/bin:/usr/bin:/bin',
      SHELL: '/bin/zsh',
      ...options.env
    }
  }
  const host = mockHost({
    capabilities: ['workspace:read', 'workspace:write', 'notifications:show', 'settings:own', 'secrets:own'],
    settings: options.settings ?? { idleSuspendMinutes: 30, mcpMode: 'codemode' },
    ...(options.secrets !== undefined ? { secrets: options.secrets } : {}),
    results: {
      'workspace.list': options.workspaceList ?? DEFAULT_WORKSPACE_LIST,
      'notifications.show': { delivered: true },
      'statusBar.update': { ok: true },
      'workspace.open': { opened: true },
      'editor.open': { opened: true },
      ...options.hostResults
    }
  })
  const worker = await mountWorker(
    {
      default: (orca: OrcaWorkerApi) => activate(withPanelIds(orca), deps),
      deactivate: () => deactivate()
    },
    {
      host,
      events: ['workspace.created', 'workspace.removed', 'workspace.changed'],
      hooks: [{ event: 'agent.launch.before', onError: 'pass' }]
    }
  )
  return {
    worker: options.keyed === false ? (worker as KeylessWorker) : keyedWorker(worker, host),
    host,
    daemon,
    clock,
    spawner,
    clipboard,
    deps,
    requests: () => daemon.requests,
    async stop() {
      try {
        await worker.deactivate()
      } finally {
        await daemon.close()
      }
    }
  }
}

/** Yields to real I/O until `load` passes. No timers or sleeps. */
export async function until<T>(
  load: () => T | Promise<T>,
  ok: (value: T) => boolean,
  turns = 4000
): Promise<T> {
  for (let i = 0; i < turns; i++) {
    const value = await load()
    if (ok(value)) return value
    await new Promise<void>((resolve) => setImmediate(resolve))
  }
  throw new Error('timed out waiting for a condition')
}

export async function stopRig(rig: Rig | null): Promise<void> {
  if (rig) await rig.stop()
}

export async function waitHealth(rig: Rig, expected: 'ok' | 'blocked' | 'checking' = 'ok') {
  return until(
    () => rig.worker.request('state.get'),
    (snapshot) => snapshot.health.state === expected
  )
}

/** Waits until the vault has answered its first start attempt (ok or unavailable). */
export async function waitVault(rig: Rig) {
  return until(
    () => rig.worker.request('state.get'),
    (snapshot) => snapshot.vault !== null && snapshot.vault.state !== 'starting'
  )
}
