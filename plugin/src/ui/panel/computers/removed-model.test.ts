import { assert, test } from 'orca/testing'
import { space } from '../../testing/snapshots.ts'
import { removedModel } from './removed-model.ts'

const nothing = { lost: false, pending: new Set<string>(), refused: new Map<string, string>() }
const gone = space('old', { removedWorkspace: 'old-feature' })

test('a computer whose workspace was removed asks what to do with it', () => {
  assert.deepEqual(removedModel({ space: gone, ...nothing }), {
    text: 'old-feature was removed. Keep its computer?',
    remove: 'Delete…',
    disabled: false,
    refused: null,
    key: 'old-feature'
  })
  assert.equal(removedModel({ space: space('a'), ...nothing }), null)
})

test('a remote computer is removed, not deleted', () => {
  assert.equal(removedModel({ space: { ...gone, backend: 'remote' }, ...nothing })!.remove, 'Remove…')
})

test('it is off while unanswered, busy or without contact, and carries its refusal', () => {
  assert.equal(removedModel({ space: gone, ...nothing, lost: true })!.disabled, true)
  assert.equal(removedModel({ space: gone, ...nothing, pending: new Set(['old']) })!.disabled, true)
  assert.equal(removedModel({ space: { ...gone, status: { kind: 'busy', op: 'deleting' } }, ...nothing })!.disabled, true)
  assert.equal(removedModel({ space: gone, ...nothing, refused: new Map([['old', 'No.']]) })!.refused, 'No.')
})
