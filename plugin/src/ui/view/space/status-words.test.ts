import { assert, test } from 'orca/testing'
import type { Backend, SpaceOp, SpaceStatus } from '../../../protocol.ts'
import { backendWord, statusWord } from './status-words.ts'

test('every backend has its word', () => {
  const words: Record<Backend, string> = { docker: 'Docker', remote: 'Remote', lume: 'Lume' }
  for (const [backend, word] of Object.entries(words)) assert.equal(backendWord(backend as Backend), word)
})

test('every status has its word, and a busy one says what is happening', () => {
  const plain: [SpaceStatus, string][] = [
    [{ kind: 'running' }, 'Running'],
    [{ kind: 'suspended', why: 'idle' }, 'Paused'],
    [{ kind: 'suspended', why: 'person' }, 'Paused'],
    [{ kind: 'stopped' }, 'Off'],
    [{ kind: 'failed', message: 'It broke.' }, 'Failed']
  ]
  for (const [status, word] of plain) assert.equal(statusWord(status, 'docker'), word)

  const busy: Record<SpaceOp, string> = {
    creating: 'Creating…',
    starting: 'Starting…',
    restarting: 'Restarting…',
    suspending: 'Suspending…',
    resuming: 'Resuming…',
    stopping: 'Stopping…',
    resetting: 'Resetting…',
    deleting: 'Deleting…'
  }
  for (const [op, word] of Object.entries(busy)) assert.equal(statusWord({ kind: 'busy', op: op as SpaceOp }, 'docker'), word)
})

test('a remote computer that is starting says Connecting…', () => {
  assert.equal(statusWord({ kind: 'busy', op: 'starting' }, 'remote'), 'Connecting…')
  assert.equal(statusWord({ kind: 'running' }, 'remote'), 'Running')
})
