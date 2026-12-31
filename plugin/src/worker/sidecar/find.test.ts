import { assert, test } from 'orca/testing'
import { fakeClock } from '../../ui/testing/fake-clock.ts'
import { realDeps, type Deps, type Spawn, type SpawnOptions } from '../deps.ts'
import { FakeChild } from '../testing/fake-spawn.ts'
import { checkPathCommand, findSidecar, PATH_CHECK_TIMEOUT_MS, searchFolders } from './find.ts'

function depsWith(env: Record<string, string | undefined>, executable: (path: string) => boolean): Deps {
  const base = realDeps()
  return {
    ...base,
    env,
    files: { ...base.files, isExecutableFile: executable }
  }
}

test('findSidecar looks in absolute PATH folders first, then the usual install folders', () => {
  const env = { PATH: '/first/bin:relative/bin:/second/bin', HOME: '/home/me' }
  assert.deepEqual(searchFolders(env), [
    '/first/bin',
    '/second/bin',
    '/home/me/.cargo/bin',
    '/home/me/.local/bin',
    '/opt/homebrew/bin',
    '/usr/local/bin'
  ])
  const paths = searchFolders(env).map((folder) => `${folder}/pasokon`)
  assert.equal(findSidecar(depsWith(env, (path) => path === paths[0])), paths[0])
  assert.equal(findSidecar(depsWith(env, (path) => path === paths[2])), paths[2])
  assert.equal(findSidecar(depsWith(env, (path) => path === paths[5])), paths[5])
  assert.equal(findSidecar(depsWith(env, (path) => path === 'relative/bin/pasokon')), null)
  assert.equal(findSidecar(depsWith(env, () => false)), null)
})

test('a folder of PATH must be absolute and HOME must be absolute for its fallbacks', () => {
  const env = { PATH: 'bin', HOME: 'relative' }
  assert.deepEqual(searchFolders(env), ['/opt/homebrew/bin', '/usr/local/bin'])
})

test('checkPathCommand runs $SHELL -lc and needs a path on stdout with exit 0', async () => {
  let seen: { command: string; args: string[]; options: SpawnOptions } | null = null
  const make = (output: string, code: number | null, hang = false): Deps => {
    const base = realDeps()
    const spawn: Spawn = (command, args, options) => {
      seen = { command, args, options }
      const child = new FakeChild()
      if (!hang) {
        queueMicrotask(() => {
          if (output) child.emitStdout(output)
          child.close(code)
        })
      }
      return child
    }
    return { ...base, env: { SHELL: '/bin/zsh', PATH: '/usr/bin' }, spawn }
  }
  assert.equal(await checkPathCommand(make('/usr/local/bin/pasokon\n', 0)), true)
  assert.equal(seen!.command, '/bin/zsh')
  assert.deepEqual(seen!.args, ['-lc', 'command -v pasokon'])
  assert.equal(seen!.options.shell, false)
  assert.equal(await checkPathCommand(make('/usr/local/bin/pasokon\n', 1)), false)
  assert.equal(await checkPathCommand(make('   \n', 0)), false)
})

test('checkPathCommand gives up after 5 s and kills the shell it started', async () => {
  const clock = fakeClock(100)
  const base = realDeps()
  let child: FakeChild | null = null
  const deps: Deps = {
    ...base,
    clock,
    env: { SHELL: '/bin/zsh' },
    spawn: () => {
      child = new FakeChild()
      return child
    }
  }
  let answer: boolean | null = null
  const pending = checkPathCommand(deps).then((ok) => {
    answer = ok
  })
  await clock.advance(PATH_CHECK_TIMEOUT_MS - 1)
  assert.equal(answer, null)
  await clock.advance(1)
  await pending
  assert.equal(answer, false)
  assert.deepEqual(child!.signals, ['SIGTERM'])
})
