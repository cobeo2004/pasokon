import { assert, test } from 'orca/testing'
import type { Lease } from '../../../protocol.ts'
import { askingLease, humanLease, space } from '../../testing/snapshots.ts'
import { needsYouModel, needsYouNews } from './needs-you-model.ts'

const askedAt = (requestedAt: number) => ({ ...(askingLease() as Extract<Lease, { owner: 'agent_requested_human' }>), requestedAt })

test('nobody asking means no row', () => {
  assert.equal(needsYouModel([space('app'), space('docs', { lease: humanLease() })], 'app'), null)
  assert.equal(needsYouModel([], null), null)
})

test('the shown Space asking is not named: the strip says it', () => {
  assert.equal(needsYouModel([space('app', { lease: askingLease() })], 'app'), null)
})

test('another Space asking is named', () => {
  const spaces = [space('app'), space('docs', { name: 'Docs bot', lease: askingLease() })]
  assert.deepEqual(needsYouModel(spaces, 'app'), { spaceId: 'docs', name: 'Docs bot' })
})

test('with no Space shown, one that asks is named', () => {
  assert.deepEqual(needsYouModel([space('app', { lease: askingLease() })], null), { spaceId: 'app', name: 'app' })
})

test('the oldest request comes first, whatever the order of the Spaces', () => {
  const spaces = [space('app'), space('late', { lease: askedAt(200) }), space('early', { lease: askedAt(100) })]
  assert.equal(needsYouModel(spaces, 'app')?.spaceId, 'early')
  // Show brings the next one.
  assert.equal(needsYouModel(spaces, 'early')?.spaceId, 'late')
})

test('two requests made at once go by id', () => {
  const spaces = [space('b', { lease: askedAt(100) }), space('a', { lease: askedAt(100) })]
  assert.equal(needsYouModel(spaces, null)?.spaceId, 'a')
})

test('the row is read out when it appears or names another Space, and not while it stays', () => {
  const docs = { spaceId: 'docs', name: 'docs' }
  assert.equal(needsYouNews(null, docs), 'docs needs you')
  assert.equal(needsYouNews('bot', docs), 'docs needs you')
  assert.equal(needsYouNews('docs', docs), null)
  assert.equal(needsYouNews('docs', null), null)
})
