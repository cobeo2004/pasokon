import { assert, test } from 'orca/testing'
import { fakeClock } from '../../ui/testing/fake-clock.ts'
import { realDeps } from '../deps.ts'
import { createFakeDaemon, type FakeDaemon } from '../testing/fake-daemon.ts'
import { until } from '../testing/rig.ts'
import { createClient, type Client } from './client.ts'
import { startWatch, type Watcher } from './watch.ts'

const flush = async (turns = 4): Promise<void> => {
  for (let i = 0; i < turns; i++) await new Promise<void>((resolve) => setImmediate(resolve))
}

async function setup() {
  const daemon = await createFakeDaemon()
  const clock = fakeClock(1000)
  const client: Client = createClient({
    deps: { ...realDeps(), clock },
    connection: () => ({ run: 1, port: daemon.port, token: daemon.token })
  })
  const snapshots: { version: number }[] = []
  const watcher: Watcher = startWatch({
    client,
    deps: { ...realDeps(), clock },
    onSnapshot: (version) => snapshots.push({ version })
  })
  return { daemon, clock, client, snapshots, watcher }
}

test('watch gets the snapshot, then long-polls after its version and delivers changes', async () => {
  const h = await setup()
  try {
    await until(() => h.snapshots.length, (count) => count >= 1)
    assert.equal(h.daemon.requests[0]!.url, '/v1/operator/snapshot')
    await until(() => h.daemon.requests.length, (count) => count >= 2)
    assert.equal(
      h.daemon.requests[1]!.url,
      '/v1/operator/snapshot?after=1&waitMs=25000'
    )
    h.daemon.update({ spaces: [] })
    await until(() => h.snapshots.length, (count) => count >= 2)
    assert.equal(h.snapshots[1]!.version, 2)
    await until(() => h.daemon.requests.length, (count) => count >= 3)
    assert.equal(
      h.daemon.requests[2]!.url,
      '/v1/operator/snapshot?after=2&waitMs=25000'
    )
  } finally {
    h.watcher.stop()
    await h.daemon.close()
  }
})

test('a failed poll waits 1 s before trying again', async () => {
  const h = await setup()
  try {
    let failed = false
    h.daemon.override = (request) => {
      if (request.path === '/v1/operator/snapshot' && request.query.after !== undefined) {
        failed = true
        return { hangUp: true }
      }
      return undefined
    }
    await until(() => failed, (value) => value)
    await flush()
    h.daemon.override = null
    assert.equal(h.snapshots.length, 1)
    const before = h.daemon.requests.length
    await h.clock.advance(999)
    await flush()
    assert.equal(h.daemon.requests.length, before, 'waits a full second')
    await h.clock.advance(1)
    await until(() => h.daemon.requests.length, (count) => count >= before + 1)
    h.daemon.bump()
    await until(() => h.snapshots.length, (count) => count >= 2)
  } finally {
    h.watcher.stop()
    await h.daemon.close()
  }
})

test('force fetches a fresh snapshot without waiting for the long poll', async () => {
  const h = await setup()
  try {
    await until(() => h.snapshots.length, (count) => count >= 1)
    await until(() => h.daemon.requests.length, (count) => count >= 2)
    await h.watcher.force()
    assert.ok(h.snapshots.length >= 2)
    const fresh = h.daemon.requests.filter(
      (request) => request.url === '/v1/operator/snapshot'
    )
    assert.equal(fresh.length, 2, 'the first get and the forced one')
  } finally {
    h.watcher.stop()
    await h.daemon.close()
  }
})

test('stop drops a poll that comes back late and cancels its wait', async () => {
  const h = await setup()
  try {
    await until(() => h.snapshots.length, (count) => count >= 1)
    await until(() => h.daemon.requests.length, (count) => count >= 2)
    h.watcher.stop()
    h.daemon.bump()
    await flush(8)
    assert.equal(h.snapshots.length, 1)
  } finally {
    await h.daemon.close()
  }
})

test('a daemon that answers nonsense retries after 1 s', async () => {
  const daemon: FakeDaemon = await createFakeDaemon()
  const clock = fakeClock(1000)
  const client = createClient({
    deps: { ...realDeps(), clock },
    connection: () => ({ run: 1, port: daemon.port, token: daemon.token })
  })
  let nonsense = true
  daemon.override = () => (nonsense ? { raw: 'not json' } : undefined)
  const snapshots: number[] = []
  const watcher = startWatch({
    client,
    deps: { ...realDeps(), clock },
    onSnapshot: (version) => snapshots.push(version)
  })
  try {
    await until(() => daemon.requests.length, (count) => count >= 1)
    await flush()
    assert.equal(snapshots.length, 0)
    nonsense = false
    await clock.advance(1000)
    await until(() => snapshots.length, (count) => count >= 1)
    assert.equal(snapshots[0], 1)
  } finally {
    watcher.stop()
    await daemon.close()
  }
})
