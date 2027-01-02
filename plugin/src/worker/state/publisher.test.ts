import { assert, test } from 'orca/testing'
import type { Snapshot } from '../../protocol.ts'
import type { OrcaWorkerApi } from 'orca/worker'
import { fakeClock } from '../../ui/testing/fake-clock.ts'
import { realDeps, type Deps } from '../deps.ts'
import { createPublisher, REST_GAP_MS, ACTIVITY_GAP_MS } from './publisher.ts'
import { createPosts } from '../posts.ts'
import { contractSpace, NOW, parts } from '../testing/wire.ts'

function setup(start = 5000, initial = parts()) {
  const clock = fakeClock(start)
  const posts: Snapshot[] = []
  const deps: Deps = { ...realDeps(), clock, env: {} }
  const publisher = createPublisher({ deps, post: (snapshot) => posts.push(snapshot), initial })
  return { clock, posts, publisher }
}

const withName = (name: string, lastActiveAt = NOW) =>
  parts({ spaces: [contractSpace('s', { name, lastActiveAt })] })

test('rev starts at Date.now and rises by one only for each posted Snapshot', async () => {
  const { clock, posts, publisher } = setup(5000)
  const first = publisher.get()
  assert.equal(first.rev, 5000)
  assert.equal(posts.length, 1)
  assert.equal(publisher.heartbeatRev(), 5000)

  publisher.apply(withName('one'))
  await clock.advance(REST_GAP_MS)
  assert.equal(posts.length, 2)
  assert.equal(posts[1]!.rev, 5001)
  assert.equal(publisher.heartbeatRev(), 5001)

  publisher.apply(withName('one'))
  await clock.advance(1000)
  assert.equal(posts.length, 2, 'no difference, no post')
  assert.equal(publisher.get().rev, 5001)
  assert.equal(posts.length, 2, 'state.get with nothing pending does not post')
})

test('a burst of 20 non-lease changes posts at most once per 500 ms, and the last state goes out', async () => {
  const { clock, posts, publisher } = setup(5000, withName('n0'))
  publisher.get()
  for (let i = 1; i <= 20; i++) publisher.apply(withName(`n${i}`))
  await clock.advance(REST_GAP_MS - 1)
  assert.equal(posts.length, 1)
  await clock.advance(1)
  assert.equal(posts.length, 2)
  assert.equal(posts[1]!.rev, 5001)
  assert.equal(posts[1]!.spaces[0]!.name, 'n20')
})

test('a lease change posts at once', async () => {
  const { clock, posts, publisher } = setup()
  publisher.get()
  await clock.advance(10)
  const leased = parts({
    spaces: [contractSpace('s', { lease: { owner: 'human', epoch: 2, since: NOW, request: null } })]
  })
  publisher.apply(leased)
  assert.equal(posts.length, 2, 'no timer needed')
  assert.equal(posts[1]!.spaces[0]!.lease.owner, 'human')
  assert.equal(posts[1]!.rev, 5001)
  assert.equal(clock.pending(), 0)
})

test('a change of only project.job.done posts at the usual gap, not as a lease change', async () => {
  const progress = (done: number) =>
    parts({
      spaces: [
        contractSpace('s', {
          project: {
            synced: null,
            manifest: null,
            job: { step: 'copying', by: 'person', startedAt: NOW, done, total: 10 },
            ready: false,
            server: null,
            failure: null,
            port: null
          }
        })
      ]
    })
  const { clock, posts, publisher } = setup(5000, progress(1))
  publisher.get()
  assert.equal(posts.length, 1)
  publisher.apply(progress(2))
  publisher.apply(progress(3))
  publisher.apply(progress(4))
  assert.equal(posts.length, 1, 'not posted at once')
  await clock.advance(REST_GAP_MS - 1)
  assert.equal(posts.length, 1)
  await clock.advance(1)
  assert.equal(posts.length, 2)
  assert.equal(posts[1]!.rev, 5001)
  assert.equal(posts[1]!.spaces[0]!.project!.job!.done, 4)
})

test('only activity fields changed posts at most once per 30 s', async () => {
  const activeLease = { owner: 'agent', epoch: 1, agent: { label: 'Claude', lastActionAt: 100 } } as const
  const { clock, posts, publisher } = setup(
    5000,
    parts({ spaces: [contractSpace('s', { lastActiveAt: NOW, lease: activeLease })] })
  )
  publisher.get()
  await clock.advance(1000)
  publisher.apply(
    parts({ spaces: [contractSpace('s', { name: 's', lastActiveAt: NOW + 1, lease: activeLease })] })
  )
  assert.equal(posts.length, 1)
  await clock.advance(ACTIVITY_GAP_MS - 1000 - 1)
  assert.equal(posts.length, 1)
  await clock.advance(1)
  assert.equal(posts.length, 2)
  assert.equal(posts[1]!.spaces[0]!.lastActiveAt, NOW + 1)

  const agentLeaseChange = parts({
    spaces: [
      contractSpace('s', {
        lease: { owner: 'agent', epoch: 1, agent: { label: 'Claude', lastActionAt: 999 } },
        lastActiveAt: NOW + 1
      })
    ]
  })
  await clock.advance(1000)
  publisher.apply(agentLeaseChange)
  assert.equal(posts.length, 2, 'only agent.lastActionAt is activity')
})

test('state.get flushes a pending post first and heartbeat does not post', async () => {
  const { clock, posts, publisher } = setup(5000, withName('n0'))
  publisher.get()
  publisher.apply(withName('pending'))
  assert.equal(posts.length, 1)
  assert.equal(publisher.heartbeatRev(), 5000)
  assert.equal(posts.length, 1)
  const answer = publisher.get()
  assert.equal(posts.length, 2)
  assert.equal(answer.rev, 5001)
  assert.equal(answer.spaces[0]!.name, 'pending')
  await clock.advance(1000)
  assert.equal(posts.length, 2)
})

test('a reverted change cancels its pending post, and peek never posts', async () => {
  const { clock, posts, publisher } = setup(5000, withName('n0'))
  publisher.get()
  publisher.apply(withName('temp'))
  publisher.apply(withName('n0'))
  assert.equal(publisher.peek().spaces[0]!.name, 'n0')
  assert.equal(posts.length, 1)
  await clock.advance(1000)
  assert.equal(posts.length, 1)
})

test('100 lease changes in 3 s post at most 26 states, and the last state is the newest', async () => {
  const clock = fakeClock(5000)
  const posted: Snapshot[] = []
  const orca = {
    panels: {
      post: (event: string, payload: unknown) => {
        if (event === 'state.changed') posted.push(payload as Snapshot)
      }
    }
  } as unknown as OrcaWorkerApi
  const posts = createPosts({ orca, clock })
  const deps: Deps = { ...realDeps(), clock, env: {} }
  const initial = parts({
    spaces: [contractSpace('s', { lease: { owner: 'agent', epoch: 1, agent: null } })]
  })
  const publisher = createPublisher({
    deps,
    post: (snapshot) => posts.state(snapshot),
    mayPostNow: () => posts.mayPostNow(),
    initial
  })
  publisher.get()
  for (let i = 1; i <= 100; i++) {
    const lease =
      i % 2 === 0
        ? ({ owner: 'agent', epoch: i + 1, agent: null } as const)
        : ({ owner: 'human', epoch: i + 1, since: NOW + i, request: null } as const)
    publisher.apply(parts({ spaces: [contractSpace('s', { lease })] }))
    await clock.advance(30)
  }
  publisher.get()
  assert.ok(posted.length <= 26, `${posted.length} posts in 3 s`)
  assert.equal(posted.at(-1)?.spaces[0]?.lease.epoch, 101)
})
