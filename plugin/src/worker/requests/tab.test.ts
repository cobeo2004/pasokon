import { afterEach, assert, test } from 'orca/testing'
import {
  existsSync,
  lstatSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  symlinkSync,
  writeFileSync
} from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { errorText } from '../../ui/core/result.ts'
import { realFiles, type Files } from '../deps.ts'
import { createFakeDaemon } from '../testing/fake-daemon.ts'
import { startWorker, stopRig, waitHealth, type Rig } from '../testing/rig.ts'
import { daemonSnapshot, daemonSpace } from '../testing/wire.ts'

const temps: string[] = []
let rig: Rig | null = null
afterEach(async () => {
  await stopRig(rig)
  rig = null
  for (const dir of temps.splice(0)) rmSync(dir, { recursive: true, force: true })
})

function tempDir(): string {
  const dir = mkdtempSync(join(tmpdir(), 'pasokon-tab-'))
  temps.push(dir)
  return dir
}

function list(paths: Record<string, string>, remote: string[] = []) {
  return {
    workspaces: Object.entries(paths).map(([id, path]) => ({
      id,
      kind: 'worktree',
      name: id,
      project: null,
      projectId: null,
      path,
      branch: null,
      hostId: remote.includes(id) ? 'ssh:box' : null
    })),
    truncated: false
  }
}

function filesWithWrites(writes: { path: string; content: string }[]): Files {
  return {
    ...realFiles,
    isExecutableFile: (path) =>
      path === '/usr/local/bin/pasokon' || realFiles.isExecutableFile(path),
    write(path, content) {
      writes.push({ path, content })
      return realFiles.write(path, content)
    }
  }
}

async function startTabWorker(options: {
  workspacePaths: Record<string, string>
  spaces: ReturnType<typeof daemonSpace>[]
  writes?: { path: string; content: string }[]
  remote?: string[]
}): Promise<Rig> {
  const daemon = await createFakeDaemon({ snapshot: daemonSnapshot({ spaces: options.spaces }) })
  const r = await startWorker({
    daemon,
    workspaceList: list(options.workspacePaths, options.remote),
    files: filesWithWrites(options.writes ?? [])
  })
  rig = r
  await waitHealth(r)
  return r
}

test('tab.open writes the real files, opens the workspace first and then the relative file', async () => {
  const ws = tempDir()
  const r = await startTabWorker({
    workspacePaths: { 'ws-local': ws },
    spaces: [daemonSpace('s1', { workspace: { id: 'ws-local', name: 'local' } })]
  })
  const answer = await r.worker.request('tab.open', { spaceId: 's1' })
  assert.deepEqual(answer, { ok: true, value: null })
  assert.equal(lstatSync(join(ws, '.pasokon')).isDirectory(), true)
  assert.equal(readFileSync(join(ws, '.pasokon', '.gitignore'), 'utf8'), '*')
  assert.equal(
    readFileSync(join(ws, '.pasokon', 's1.pasokon'), 'utf8'),
    '{"version":1,"spaceId":"s1"}'
  )
  const openings = r.host.calls
    .filter((call) => call.method === 'workspace.open' || call.method === 'editor.open')
    .map((call) => [call.method, call.params])
  assert.deepEqual(openings, [
    ['workspace.open', { workspaceId: 'ws-local' }],
    ['editor.open', { workspaceId: 'ws-local', path: '.pasokon/s1.pasokon' }]
  ])
})

test('tab.open does not rewrite equal content, and rewrites only what differs', async () => {
  const ws = tempDir()
  const writes: { path: string; content: string }[] = []
  const r = await startTabWorker({
    workspacePaths: { 'ws-local': ws },
    spaces: [daemonSpace('s1', { workspace: { id: 'ws-local', name: 'local' } })],
    writes
  })
  assert.ok((await r.worker.request('tab.open', { spaceId: 's1' })).ok)
  assert.equal(writes.length, 2)
  assert.ok((await r.worker.request('tab.open', { spaceId: 's1' })).ok)
  assert.equal(writes.length, 2, 'equal content is not written again')

  writeFileSync(join(ws, '.pasokon', 's1.pasokon'), '{"version":1,"spaceId":"old"}')
  assert.ok((await r.worker.request('tab.open', { spaceId: 's1' })).ok)
  assert.equal(writes.length, 3, 'only the file that differs')
  assert.equal(
    readFileSync(join(ws, '.pasokon', 's1.pasokon'), 'utf8'),
    '{"version":1,"spaceId":"s1"}'
  )
})

test('tab.open refuses symlinks and writes nothing, in either order', async () => {
  const ws = tempDir()
  const outside = tempDir()
  const target = join(outside, 'target')
  writeFileSync(target, 'original')
  const r = await startTabWorker({
    workspacePaths: { 'ws-local': ws },
    spaces: [daemonSpace('s1', { workspace: { id: 'ws-local', name: 'local' } })]
  })

  const dir = join(ws, '.pasokon')
  mkdirSync(dir)
  symlinkSync(target, join(dir, '.gitignore'))
  const first = await r.worker.request('tab.open', { spaceId: 's1' })
  assert.deepEqual(first, {
    ok: false,
    error: { code: 'backend_failed', message: errorText('backend_failed') }
  })
  assert.equal(existsSync(join(dir, 's1.pasokon')), false, 'nothing else is written')
  assert.equal(readFileSync(target, 'utf8'), 'original')

  rmSync(dir, { recursive: true, force: true })
  mkdirSync(dir)
  symlinkSync(target, join(dir, 's1.pasokon'))
  const second = await r.worker.request('tab.open', { spaceId: 's1' })
  assert.equal(!second.ok && second.error.code, 'backend_failed')
  assert.equal(existsSync(join(dir, '.gitignore')), false, 'nothing else is written')
  assert.equal(readFileSync(target, 'utf8'), 'original')
  assert.equal(
    r.host.calls.some((call) => call.method === 'workspace.open' || call.method === 'editor.open'),
    false
  )

  rmSync(dir, { recursive: true, force: true })
  symlinkSync(outside, dir)
  const third = await r.worker.request('tab.open', { spaceId: 's1' })
  assert.equal(!third.ok && third.error.code, 'backend_failed')
  assert.equal(existsSync(join(outside, '.gitignore')), false)
  assert.equal(existsSync(join(outside, 's1.pasokon')), false)
})

test('a standalone Space uses the focused local workspace, and no local workspace is refused', async () => {
  const local = tempDir()
  const other = tempDir()
  const r = await startTabWorker({
    workspacePaths: { 'ws-local': local, 'ws-other': other, 'ssh-one': '/home/me/ssh' },
    spaces: [
      daemonSpace('s1', { workspace: null }),
      daemonSpace('s2', { workspace: { id: 'ssh-one', name: 'ssh' } })
    ],
    remote: ['ssh-one']
  })

  const none = await r.worker.request('tab.open', { spaceId: 's1' })
  assert.deepEqual(none, {
    ok: false,
    error: { code: 'no_local_workspace', message: errorText('no_local_workspace') }
  })

  await r.worker.emit('workspace.changed', {
    context: {
      workspaceId: 'ws-local',
      branch: 'main',
      displayName: 'local',
      terminals: []
    }
  })
  assert.deepEqual((await r.worker.request('state.get')).focused, {
    id: 'ws-local',
    name: 'ws-local',
    local: true
  })
  assert.ok((await r.worker.request('tab.open', { spaceId: 's1' })).ok)
  assert.ok(existsSync(join(local, '.pasokon', 's1.pasokon')))
  assert.ok((await r.worker.request('tab.open', { spaceId: 's2' })).ok)
  assert.ok(existsSync(join(local, '.pasokon', 's2.pasokon')), 'a remote own workspace falls back')
  assert.equal(existsSync(join(other, '.pasokon')), false)

  await r.worker.emit('workspace.changed', {
    context: {
      workspaceId: 'ssh-one',
      branch: 'main',
      displayName: 'ssh',
      terminals: []
    }
  })
  assert.deepEqual((await r.worker.request('state.get')).focused, {
    id: 'ssh-one',
    name: 'ssh-one',
    local: false
  })
  const refused = await r.worker.request('tab.open', { spaceId: 's1' })
  assert.deepEqual(refused, {
    ok: false,
    error: { code: 'no_local_workspace', message: errorText('no_local_workspace') }
  })

  await r.worker.emit('workspace.changed', { context: null })
  assert.equal((await r.worker.request('state.get')).focused, null)
})

test('tab.open checks its input and needs a known Space and a ready daemon', async () => {
  const ws = tempDir()
  const r = await startTabWorker({
    workspacePaths: { 'ws-local': ws },
    spaces: [daemonSpace('s1', { workspace: { id: 'ws-local', name: 'local' } })]
  })
  const missing = await r.worker.request('tab.open', { spaceId: 'nope' })
  assert.deepEqual(missing, {
    ok: false,
    error: { code: 'space_not_found', message: errorText('space_not_found') }
  })
  const bad = await r.worker.request('tab.open', { spaceId: '../x' })
  assert.equal(!bad.ok && bad.error.code, 'invalid_input')

  await stopRig(rig)
  rig = null
  const notReady = await startWorker({ spawnBehavior: { kind: 'silent' } })
  const stopped = await notReady.worker.request('tab.open', { spaceId: 's1' })
  assert.deepEqual(stopped, {
    ok: false,
    error: { code: 'not_ready', message: errorText('not_ready') }
  })
  rig = notReady
})
