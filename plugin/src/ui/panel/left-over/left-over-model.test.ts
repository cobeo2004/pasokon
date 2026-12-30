import { assert, test } from 'orca/testing'
import type { Orphan } from '../../../protocol.ts'
import { snapshot } from '../../testing/snapshots.ts'
import { leftOverModel } from './left-over-model.ts'

const WHEN = Date.UTC(2026, 11, 30, 10, 0)
const orphan = (runtimeId: string, over: Partial<Orphan> = {}): Orphan => ({
  runtimeId,
  backend: 'docker',
  label: `pasokon-${runtimeId}`,
  createdAt: null,
  running: true,
  workspaceName: null,
  ...over
})

type Input = Parameters<typeof leftOverModel>[0]
const model = (orphans: Orphan[], over: Partial<Input> = {}) =>
  leftOverModel({
    snapshot: snapshot(1, { orphans }),
    lost: false,
    pending: new Set(),
    refused: new Map(),
    locale: 'en-AU',
    ...over
  })

test('there is nothing without left-over computers or a Snapshot', () => {
  assert.deepEqual(model([]), [])
  assert.deepEqual(model([], { snapshot: null }), [])
})

test('each row says whether it runs, its backend, and where and when it came from, where known', () => {
  const rows = model([
    orphan('a', { workspaceName: 'docs', createdAt: WHEN }),
    orphan('b', { running: false, backend: 'lume' })
  ])
  const when = new Intl.DateTimeFormat('en-AU', { dateStyle: 'medium', timeStyle: 'short' }).format(WHEN)
  assert.deepEqual(
    rows.map((row) => [row.id, row.label, row.facts]),
    [
      ['a', 'pasokon-a', `Running · Docker · From docs · Started ${when}`],
      ['b', 'pasokon-b', 'Off · Lume']
    ]
  )
})

test('a time that cannot be read is left out, and a language the browser lacks still dates it', () => {
  assert.equal(model([orphan('a', { createdAt: Number.NaN })])[0]!.facts, 'Running · Docker')
  assert.equal(model([orphan('a', { createdAt: 9e15 })])[0]!.facts, 'Running · Docker')
  assert.match(model([orphan('a', { createdAt: WHEN })], { locale: 'not a tag' })[0]!.facts, /Started .*2026/)
})

test('Stop is there only while it runs', () => {
  const [on, off] = model([orphan('a'), orphan('b', { running: false })])
  assert.deepEqual(on!.stop, { disabled: false })
  assert.equal(off!.stop, null)
})

test('a row is off while its request is unanswered or without contact, and carries its refusal', () => {
  const pending = model([orphan('a'), orphan('b')], { pending: new Set(['a']), refused: new Map([['b', 'No.']]) })
  assert.deepEqual(pending.map((row) => [row.disabled, row.refused]), [[true, null], [false, 'No.']])
  assert.equal(model([orphan('a')], { lost: true })[0]!.disabled, true)
})
