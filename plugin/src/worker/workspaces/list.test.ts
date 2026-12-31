import { assert, test } from 'orca/testing'
import type { OrcaWorkerApi } from 'orca/worker'
import { createWorkspaces, isAbsolutePath, isLocalWorkspace, isWslPath } from './list.ts'

function row(id: string, hostId: string | null, path: string, name = id) {
  return { id, kind: 'worktree', name, path, hostId, branch: null }
}

test('a local workspace has a local host id, an absolute path and is not a WSL path', () => {
  assert.equal(isLocalWorkspace({ hostId: null, path: '/Users/me/project' }), true)
  assert.equal(isLocalWorkspace({ hostId: 'local', path: '/Users/me/project' }), true)
  assert.equal(isLocalWorkspace({ hostId: 'ssh:box', path: '/home/me/project' }), false)
  assert.equal(isLocalWorkspace({ hostId: 'runtime:wsl', path: '/home/me/project' }), false)
  assert.equal(isLocalWorkspace({ hostId: 'local', path: 'relative/project' }), false)
  assert.equal(isAbsolutePath('C:\\work'), true)
  assert.equal(isAbsolutePath('work'), false)
  for (const path of [
    '\\\\wsl.localhost\\Ubuntu\\home\\me',
    '\\\\WSL.LOCALHOST\\Ubuntu\\home\\me',
    '\\\\wsl$\\Ubuntu\\home\\me',
    '//wsl.localhost/Ubuntu/home/me',
    '//WSL.LOCALHOST/Ubuntu/home/me'
  ]) {
    assert.equal(isWslPath(path), true, path)
    assert.equal(isLocalWorkspace({ hostId: 'local', path }), false, path)
  }
})

test('refresh caches the list and workspaces expose only local ones', async () => {
  let answer: unknown = {
    workspaces: [
      row('local', null, '/Users/me/project', 'Project'),
      row('android', 'ssh:box', '/home/me/project', 'Box'),
      row('wsl', 'local', '\\\\wsl.localhost\\Ubuntu\\home\\me'),
      row('relative', 'local', 'relative/path'),
      row('other', null, '/Users/me/other', 'Other')
    ],
    truncated: true
  }
  const calls: string[] = []
  const orca = {
    host: {
      call: async (method: string) => {
        calls.push(method)
        return answer
      }
    }
  } as unknown as OrcaWorkerApi
  let changes = 0
  const workspaces = createWorkspaces(orca, { onChange: () => (changes += 1) })
  const result = await workspaces.refresh()
  assert.deepEqual(calls, ['workspace.list'])
  assert.equal(result?.wholeCount, 5)
  assert.equal(result?.truncated, true)
  assert.deepEqual(workspaces.localRows(), [
    { id: 'local', name: 'Project', path: '/Users/me/project' },
    { id: 'other', name: 'Other', path: '/Users/me/other' }
  ])
  assert.equal(workspaces.findLocal('local')?.name, 'Project')
  assert.equal(workspaces.findLocal('android'), null)
  assert.equal(workspaces.findLocal('wsl'), null)
  assert.equal(changes, 1)
  assert.deepEqual(workspaces.last(), result)
})

test('a failed list changes nothing and returns null', async () => {
  let fail = false
  const orca = {
    host: {
      call: async () => {
        if (fail) throw new Error('host failed')
        return { workspaces: [row('one', null, '/Users/me/one')], truncated: false }
      }
    }
  } as unknown as OrcaWorkerApi
  let changes = 0
  const workspaces = createWorkspaces(orca, { onChange: () => (changes += 1) })
  assert.ok(await workspaces.refresh())
  assert.equal(changes, 1)
  fail = true
  assert.equal(await workspaces.refresh(), null)
  assert.equal(changes, 1)
  assert.deepEqual(workspaces.localRows(), [{ id: 'one', name: 'one', path: '/Users/me/one' }])
})

test('focused is looked up in the list and is null when there is none', async () => {
  const answer = {
    workspaces: [
      row('local', 'local', '/Users/me/local', 'Here'),
      row('remote', 'ssh:box', '/home/me/remote', 'Elsewhere')
    ],
    truncated: false
  }
  const orca = { host: { call: async () => answer } } as unknown as OrcaWorkerApi
  const workspaces = createWorkspaces(orca, { onChange() {} })
  await workspaces.refresh()
  assert.equal(workspaces.focused(), null)
  workspaces.setFocused('local')
  assert.deepEqual(workspaces.focused(), { id: 'local', name: 'Here', local: true })
  workspaces.setFocused('remote')
  assert.deepEqual(workspaces.focused(), { id: 'remote', name: 'Elsewhere', local: false })
  workspaces.setFocused('missing')
  assert.equal(workspaces.focused(), null)
  workspaces.setFocused(null)
  assert.equal(workspaces.focused(), null)
})
