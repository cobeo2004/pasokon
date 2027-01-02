// What is said of a project: a job that got there and a new failure, only for the computer on show.

import { assert, test } from 'orca/testing'
import type { Project, Space } from '../../../protocol.ts'
import { project, space } from '../../testing/snapshots.ts'
import { createProjectNews } from './project-news.ts'
import { syncedText } from './project-words.ts'

const NOW = new Date(2027, 0, 3, 15, 0).getTime()
const DOCS = { id: 'ws-docs', name: 'docs' }
const synced = (at: number) => ({ workspace: DOCS, at, files: 412, bytes: 9000 })
const job = (step: NonNullable<Project['job']>['step'], startedAt = 1) => ({
  step,
  by: 'person' as const,
  startedAt,
  done: step === 'copying' ? 120 : null,
  total: step === 'copying' ? 412 : null
})
const server = { state: 'running' as const, url: 'http://localhost:5173' }
const failure = { code: 'setup_failed' as const, message: 'Setup failed.', details: ['x'], output: true }

/** Watches these one after another, and answers the sentences heard. */
function heard(...seen: (Partial<Project> | Space | null)[]) {
  const news = createProjectNews()
  return heardBy(news, ...seen)
}
const heardBy = (news: ReturnType<typeof createProjectNews>, ...seen: (Partial<Project> | Space | null)[]) =>
  seen.flatMap((next) => {
    const of = next === null ? null : 'id' in next ? (next as Space) : space('bot', { project: project(next as Partial<Project>) })
    const told = news.watch(of, 'en-GB', NOW)
    return told ? [told.text] : []
  })

const LINE_1 = syncedText(synced(NOW), 'en-GB', NOW)

test('a sync that ends is said as line 1, with never a count of its progress', () => {
  assert.deepEqual(heard({}, { job: job('checking') }, { job: job('copying') }, { synced: synced(NOW) }), [LINE_1])
})

test('a setup that ends is said as Setup finished, also when it ends while starting the server', () => {
  const steps = [{}, { job: job('copying') }, { job: job('setup') }]
  assert.deepEqual(heard(...steps, { ready: true }), ['Setup finished'])
  assert.deepEqual(heard(...steps, { job: job('starting') }, { ready: true, server }), ['Setup finished'])
})

test('a start that ends is said as the server line', () => {
  assert.deepEqual(heard({ ready: true }, { ready: true, job: job('starting') }, { ready: true, server }), ['Server ready at http://localhost:5173'])
})

test('nothing is said of a job that did not get there', () => {
  assert.deepEqual(heard({ synced: synced(1) }, { synced: synced(1), job: job('copying') }, { synced: synced(1) }), [], 'a sync')
  assert.deepEqual(heard({}, { job: job('setup') }, { synced: synced(NOW) }), [], 'a setup')
  assert.deepEqual(heard({ ready: true }, { ready: true, job: job('starting') }, { ready: true }), [], 'a start')
})

test('a new failure is said by its message alone, once, and a job that failed says nothing else', () => {
  assert.deepEqual(heard({}, { job: job('setup') }, { failure }, { failure }, { failure, port: 5173 }), ['Setup failed.'])
  assert.deepEqual(heard({}, { failure }), ['Setup failed.'], 'one whose job was never seen')
  assert.deepEqual(heard({ failure }, { job: job('setup') }, { failure }), ['Setup failed.'], 'the same once more, after another run')
  assert.deepEqual(heard({ failure }, { failure }), [], 'one there as the computer came on show')
})

test('only a change seen while the computer was on show', () => {
  const other = space('web', { project: project() })
  const busy = { job: job('setup') }
  assert.deepEqual(heard({}, busy, other, { ready: true }), [], 'another computer was on show as it ended')
  assert.deepEqual(heard({}, busy, null, { failure }), [], 'none was on show')
  assert.deepEqual(heard(space('bot'), { failure }), [], 'nothing was known of it')
  assert.deepEqual(heard(busy, { ready: true }), ['Setup finished'], 'it came on show with the job running')
})

test('nothing of a job this page cancelled, whether the answer or the Snapshot comes first', () => {
  for (const first of ['answer', 'snapshot']) {
    const news = createProjectNews()
    heardBy(news, { ready: true }, { ready: true, job: job('setup') })
    news.cancelSent('bot', 1)
    if (first === 'answer') assert.equal(news.cancelAnswered('bot', true), null)
    assert.deepEqual(heardBy(news, { ready: true }), [], first)
    if (first === 'snapshot') assert.equal(news.cancelAnswered('bot', true), null)
  }
})

test('a Cancel that was refused holds nothing back', () => {
  const news = createProjectNews()
  heardBy(news, { ready: true }, { ready: true, job: job('setup') })
  news.cancelSent('bot', 1)
  assert.deepEqual(heardBy(news, { ready: true }), [])
  assert.deepEqual(news.cancelAnswered('bot', false), { text: 'Setup finished', failed: false })
  news.cancelSent('bot', 2)
  assert.equal(news.cancelAnswered('bot', false), null)
  assert.deepEqual(heardBy(news, { ready: true, job: job('setup', 2) }, { ready: true }), ['Setup finished'])
})

test('what is held for a Cancel is dropped once another computer is on show', () => {
  const news = createProjectNews()
  heardBy(news, { ready: true }, { ready: true, job: job('setup') })
  news.cancelSent('bot', 1)
  heardBy(news, { ready: true }, space('web', { project: project() }))
  assert.equal(news.cancelAnswered('bot', false), null)
})

test('a failure after a Cancel is still said', () => {
  const news = createProjectNews()
  heardBy(news, {}, { job: job('setup') })
  news.cancelSent('bot', 1)
  news.cancelAnswered('bot', true)
  assert.deepEqual(heardBy(news, { failure }), ['Setup failed.'])
})
