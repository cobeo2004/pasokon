import { assert, test } from 'orca/testing'
import type { Space } from '../../../protocol.ts'
import { askingLease, humanLease, snapshot, space } from '../../testing/snapshots.ts'
import { computersModel } from './computers-model.ts'

const APP = { id: 'ws-app', name: 'app' }
const DOCS = { id: 'ws-docs', name: 'docs' }
const focused = { ...APP, local: true }

const made = (spaces: Space[], shown: Space | null = null, over = {}) =>
  computersModel(snapshot(1, { spaces, focused, ...over }), shown)

const shape = (model: ReturnType<typeof computersModel>) =>
  model.groups.map((group) => [group.title, group.rows.map((row) => row.id)])

test('this workspace, other workspaces, then standalone', () => {
  const spaces = [
    space('alone'),
    space('theirs', { workspace: DOCS }),
    space('mine', { workspace: APP })
  ]
  assert.deepEqual(shape(made(spaces)), [
    ['This workspace', ['mine']],
    ['Other workspaces', ['theirs']],
    ['Standalone', ['alone']]
  ])
})

test('a group with nothing in it is left out', () => {
  assert.deepEqual(shape(made([space('alone')])), [['Standalone', ['alone']]])
  assert.deepEqual(shape(made([])), [])
})

test('with no workspace focused, every bound Space is in another one', () => {
  assert.deepEqual(shape(made([space('mine', { workspace: APP })], null, { focused: null })), [
    ['Other workspaces', ['mine']]
  ])
})

test('a Space whose workspace was removed stands alone', () => {
  assert.deepEqual(shape(made([space('old', { removedWorkspace: 'old' })])), [['Standalone', ['old']]])
})

test('each group is in order of name, then id', () => {
  const spaces = [
    space('z', { name: 'beta' }),
    space('n2', { name: 'alpha' }),
    space('n1', { name: 'alpha' }),
    space('c', { name: 'Charlie' })
  ]
  assert.deepEqual(shape(made(spaces)), [['Standalone', ['n1', 'n2', 'z', 'c']]])
})

test('a row has its name, status word, request and whether it is the one shown', () => {
  const app = space('app', { name: 'App', lease: askingLease() })
  const docs = space('docs', { status: { kind: 'suspended', why: 'idle' } })
  const rows = made([app, docs], docs).groups[0]!.rows
  assert.deepEqual(rows, [
    { id: 'app', name: 'App', tone: 'running', status: 'Running', needsYou: true, current: false },
    { id: 'docs', name: 'docs', tone: 'suspended', status: 'Paused', needsYou: false, current: true }
  ])
})

test('the shown Space is read with the newest lease known', () => {
  const before = space('app', { lease: askingLease(2) })
  const after = space('app', { lease: humanLease(3) })
  assert.equal(made([before], after).groups[0]!.rows[0]!.needsYou, false)
})

test('the heading counts what is running', () => {
  assert.equal(made([], null, { running: { count: 2, max: 3 } }).running, '2 of 3 running')
})

test('a remote computer that is starting reads Connecting… in the list', () => {
  const starting = { kind: 'busy', op: 'starting' } as const
  const rows = made([space('far', { backend: 'remote', status: starting }), space('near', { status: starting })]).groups[0]!.rows
  assert.deepEqual(
    rows.map((row) => [row.id, row.status]),
    [
      ['far', 'Connecting…'],
      ['near', 'Starting…']
    ]
  )
})
