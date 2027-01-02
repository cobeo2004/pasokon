import { assert, test } from 'orca/testing'
import type { SpaceStatus } from '../../../protocol.ts'
import { space } from '../../testing/snapshots.ts'
import { titleModel } from './toolbar-model.ts'

test('the toolbar names the Space and says its status in words, with a tone for the dot', () => {
  const cases: [SpaceStatus, string][] = [
    [{ kind: 'running' }, 'Running'],
    [{ kind: 'suspended', why: 'idle' }, 'Paused'],
    [{ kind: 'suspended', why: 'person' }, 'Paused'],
    [{ kind: 'stopped' }, 'Off'],
    [{ kind: 'failed', message: 'It stopped.' }, 'Failed'],
    [{ kind: 'busy', op: 'restarting' }, 'Restarting…']
  ]
  for (const [status, word] of cases) {
    assert.deepEqual(titleModel(space('app', { name: 'My app', status })), { name: 'My app', status: word, tone: status.kind })
  }
})

test('a remote computer that is starting reads Connecting…', () => {
  const far = space('far', { backend: 'remote', status: { kind: 'busy', op: 'starting' } })
  assert.equal(titleModel(far).status, 'Connecting…')
})
