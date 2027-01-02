import { afterEach, assert, test } from 'orca/testing'
import type { Failure, Result } from '../protocol.ts'
import { createFakeDaemon } from './testing/fake-daemon.ts'
import { startWorker, stopRig, until, waitHealth, type Rig } from './testing/rig.ts'
import { askingLease, daemonProject, daemonSnapshot, daemonSpace, remoteSpace } from './testing/wire.ts'
import { REMOTE_TOKENS_KEY } from './remote/store.ts'
import { startStoreWorker } from './vault/store-rig.ts'
import { DRAFT_ID, draftJson, loginDraft, apiDraft, envDraft } from './vault/fixtures.ts'

const NOTE = 'NOTE-MARKER-1a2b3c'
const REASON = 'REASON-MARKER-4d5e6f'
const REMOTE = 'REMOTE-TOKEN-MARKER-7g8h9i'
const OPERATOR = 'OPERATOR-TOKEN-MARKER-0j1k2l'

let rig: Rig | null = null
afterEach(async () => {
  await stopRig(rig)
  rig = null
})

test('note, reason and token markers reach no log, error, or (tokens) post', async () => {
  const daemon = await createFakeDaemon({
    token: OPERATOR,
    snapshot: daemonSnapshot({
      spaces: [
        daemonSpace('app', {
          name: 'App',
          lease: askingLease({ reason: REASON, agent: { label: 'Claude' } })
        })
      ]
    })
  })
  const r = await startWorker({ daemon })
  rig = r
  await waitHealth(r)
  const errors: Failure[] = []
  const keep = (result: Result<unknown>) => {
    if (!result.ok) errors.push(result.error)
    return result
  }

  const first = await r.worker.request('state.get')
  assert.ok(JSON.stringify(first).includes(REASON), 'the reason reaches the UI through the Snapshot')

  keep(
    await r.worker.request('lease.handBack', {
      spaceId: 'app',
      epoch: 2,
      note: NOTE
    })
  )
  keep(
    await r.worker.request('space.create', {
      name: 'Remote',
      workspaceId: null,
      source: { kind: 'remote', url: 'https://box.example', token: REMOTE }
    })
  )
  daemon.override = () => ({ status: 409, json: { error: { code: 'stale_lease', message: 'Control moved.' } } })
  keep(await r.worker.request('lease.handBack', { spaceId: 'app', epoch: 2, note: NOTE }))
  daemon.override = null

  // A refused token must not come back in an error either.
  daemon.setToken('some-other-token')
  keep(await r.worker.request('space.run', { spaceId: 'app', op: 'stop' }))
  daemon.setToken(OPERATOR)

  const logs = r.worker.logs.join('\n')
  const posts = JSON.stringify(r.worker.posts)
  const failureText = JSON.stringify(errors)
  for (const marker of [NOTE, REASON, REMOTE, OPERATOR]) {
    assert.equal(logs.includes(marker), false, `log has ${marker}`)
    assert.equal(failureText.includes(marker), false, `error has ${marker}`)
  }
  for (const token of [REMOTE, OPERATOR]) {
    assert.equal(posts.includes(token), false, `post has ${token}`)
  }
  assert.equal(r.worker.refusals.length, 0)
})

test('typed keys, positions, frame bytes and viewer ids reach no log and no error', async () => {
  const daemon = await createFakeDaemon({
    snapshot: daemonSnapshot({ spaces: [daemonSpace('app')] })
  })
  const TYPED = 'TYPED-KEY-MARKER-9z8y7x'
  const CODE = 'CODE-MARKER-6w5v4u'
  const FRAME = 'FRAME-BYTES-MARKER-3t2s1r'
  const r = await startWorker({ daemon })
  rig = r
  await waitHealth(r)
  const opened = await r.worker.request(
    'viewer.open',
    { spaceId: 'app', profile: 'panel', codecs: ['h264', 'jpeg'], takeOver: true },
    { panel: 'panel' }
  )
  assert.ok(opened.ok)
  const viewerId = opened.value.viewerId
  const errors: Failure[] = []
  const keep = (result: Result<unknown>) => {
    if (!result.ok) errors.push(result.error)
    return result
  }
  const stream = daemon.viewers.at(-1)!
  stream.frame({ epoch: 1, codec: 'h264', key: true, width: 960, height: 600, timestampUs: 1 },
    new TextEncoder().encode(FRAME))
  for (let i = 0; i < 20; i++) await new Promise<void>((resolve) => setImmediate(resolve))
  await r.clock.advance(0)

  daemon.override = (request) =>
    request.path.endsWith('/input')
      ? { status: 409, json: { error: { code: 'stale_lease', message: 'Control moved.' } } }
      : undefined
  keep(await r.worker.request('viewer.input', {
    viewerId,
    epoch: 1,
    events: [
      { kind: 'move', x: 0.25, y: 0.75, mods: [] },
      { kind: 'key', key: TYPED, code: CODE, down: true, repeat: false, mods: [] },
      { kind: 'key', key: TYPED, code: CODE, down: false, repeat: false, mods: [] }
    ]
  }))
  keep(await r.worker.request('viewer.input', {
    viewerId,
    epoch: 1,
    events: [{ kind: 'key', key: TYPED.repeat(10), code: CODE, down: true, repeat: false, mods: [] }]
  }))
  const logs = r.worker.logs.join('\n')
  const failureText = JSON.stringify(errors)
  const postText = JSON.stringify(r.worker.posts.filter((post) => post.event !== 'viewer.frame'))
  const frameBase64 = Buffer.from(new TextEncoder().encode(FRAME)).toString('base64')
  for (const marker of [TYPED, CODE, FRAME, frameBase64]) {
    assert.equal(logs.includes(marker), false, `log has ${marker}`)
    assert.equal(failureText.includes(marker), false, `error has ${marker}`)
  }
  assert.equal(logs.includes(viewerId), false, 'log has viewer id')
  assert.equal(failureText.includes(viewerId), false, 'error has viewer id')
  assert.equal(postText.includes(TYPED), false, 'input is never posted')
  assert.equal(postText.includes(viewerId), false, 'no other post has the viewer id')
})

test('a remote token appears only in secrets.set and the requests that give it to the service', async () => {
  const TOKEN = 'REMOTE-PRIV-TOKEN-1a2b'
  const WRONG = 'REMOTE-PRIV-WRONG-3c4d'
  const daemon = await createFakeDaemon({ snapshot: daemonSnapshot() })
  daemon.override = (request) => {
    if (request.method !== 'POST' || request.path !== '/v1/operator/spaces') return undefined
    const body = request.body as { remote?: { token?: unknown } } | undefined
    if (body?.remote?.token === WRONG) {
      return { status: 400, json: { error: { code: 'invalid_input', message: 'The computer refused the token.' } } }
    }
    return undefined
  }
  const r = await startWorker({ daemon, secrets: { [REMOTE_TOKENS_KEY]: '{}' } })
  rig = r
  await waitHealth(r)
  const waitSnapshotFrom = async (from: number): Promise<void> => {
    const version = daemon.version()
    await until(() => r.requests().slice(from).some((request) =>
      request.method === 'GET' && request.path === '/v1/operator/snapshot' &&
      request.query.after === String(version)), (found) => found)
  }

  const created = await r.worker.request('space.create', {
    name: 'Far',
    workspaceId: null,
    source: { kind: 'remote', url: 'https://box.example', token: TOKEN }
  })
  assert.deepEqual(created, { ok: true, value: { spaceId: 'space-created' } })
  let before = r.requests().length
  daemon.update({ spaces: [remoteSpace('space-created')] })
  await waitSnapshotFrom(before)

  const refused = await r.worker.request('space.create', {
    name: 'Wrong',
    workspaceId: null,
    source: { kind: 'remote', url: 'https://wrong.example', token: WRONG }
  })
  assert.equal(!refused.ok && refused.error.code, 'invalid_input')

  r.spawner.children[0]!.child.close(1)
  await r.clock.advance(1_000)
  await until(
    () =>
      r.requests().filter(
        (request) =>
          request.method === 'PUT' &&
          request.path === '/v1/operator/spaces/space-created/token'
      ).length,
    (count) => count >= 1
  )

  const deleted = await r.worker.request('space.run', {
    spaceId: 'space-created',
    op: 'delete'
  })
  assert.deepEqual(deleted, { ok: true, value: null })
  before = r.requests().length
  daemon.update({ spaces: [] })
  await waitSnapshotFrom(before)
  await until(() => r.host.data().secrets[REMOTE_TOKENS_KEY], (value) => value === undefined)

  const logs = r.worker.logs.join('\n')
  const posts = JSON.stringify(r.worker.posts)
  const answers = JSON.stringify([created, refused, deleted])
  const snapshots = JSON.stringify([await r.worker.request('state.get'), daemon.snapshot()])
  for (const marker of [TOKEN, WRONG]) {
    for (const [name, text] of Object.entries({ log: logs, post: posts, answer: answers, snapshot: snapshots })) {
      assert.equal(text.includes(marker), false, `${name} has ${marker}`)
    }
  }
  let saved = false
  for (const call of r.host.calls) {
    const text = JSON.stringify(call)
    if (text.includes(TOKEN)) {
      assert.equal(call.method, 'secrets.set', `host call ${call.method} has the token`)
      saved = true
    }
    assert.equal(text.includes(WRONG), false, `host call ${call.method} has the wrong token`)
  }
  assert.ok(saved, 'the token was saved with secrets.set')

  const serviceRequests = r.requests()
  for (const request of serviceRequests) {
    const outsideBody = request.path + JSON.stringify(request.headers)
    assert.equal(outsideBody.includes(TOKEN), false)
    assert.equal(outsideBody.includes(WRONG), false)
  }
  const tokenRequests = serviceRequests.filter((request) => request.rawBody.includes(TOKEN))
  assert.equal(tokenRequests.length, 2)
  const createPost = tokenRequests.find(
    (request) => request.method === 'POST' && request.path === '/v1/operator/spaces'
  )
  const tokenPut = tokenRequests.find(
    (request) =>
      request.method === 'PUT' && request.path === '/v1/operator/spaces/space-created/token'
  )
  assert.ok(createPost)
  assert.equal((createPost.body as { remote: { token: string } }).remote.token, TOKEN)
  assert.ok(tokenPut)
  assert.deepEqual(tokenPut.body, { token: TOKEN })
  const wrongRequests = serviceRequests.filter((request) => request.rawBody.includes(WRONG))
  assert.equal(wrongRequests.length, 1)
  assert.equal(wrongRequests[0]!.method, 'POST')
  assert.equal(wrongRequests[0]!.path, '/v1/operator/spaces')
  assert.equal((wrongRequests[0]!.body as { remote: { token: string } }).remote.token, WRONG)
  assert.equal(r.worker.refusals.length, 0)
})

test('a workspace path, name, output lines and failure text reach no log', async () => {
  const PATH = 'PRIV-PATH-MARKER-7k2m'
  const NAME = 'PRIV-NAME-MARKER-3n8p'
  const LINE = 'PRIV-OUTPUT-MARKER-9q4r'
  const MESSAGE = 'PRIV-MESSAGE-MARKER-5t6s'
  const DETAIL = 'PRIV-DETAIL-MARKER-2w1v'
  const workspaceList = {
    workspaces: [
      {
        id: 'ws', kind: 'worktree', name: NAME, project: null, projectId: null,
        path: `/tmp/${PATH}`, branch: null, hostId: null
      }
    ],
    truncated: false
  }
  const daemon = await createFakeDaemon({
    snapshot: daemonSnapshot({
      spaces: [
        daemonSpace('app', {
          workspace: { id: 'ws', name: NAME },
          project: daemonProject({
            failure: { code: 'setup_failed', message: MESSAGE, details: [DETAIL], output: true }
          })
        })
      ]
    })
  })
  const r = await startWorker({ daemon, workspaceList })
  rig = r
  await waitHealth(r)
  r.daemon.override = (request) => {
    if (request.path.endsWith('/project/output')) {
      return { json: { lines: [LINE], truncated: false } }
    }
    if (request.path.endsWith('/project/run')) {
      return { status: 500, json: { error: { code: 'sync_failed', message: MESSAGE } } }
    }
    return undefined
  }
  await r.worker.request('project.run', { spaceId: 'app', op: 'sync', workspaceId: 'ws' })
  await r.worker.request('project.output', { spaceId: 'app' })
  await r.worker.request('project.run', { spaceId: 'app', op: 'stop', workspaceId: null })
  const logs = r.worker.logs.join('\n')
  for (const marker of [PATH, NAME, LINE, MESSAGE, DETAIL]) {
    assert.equal(logs.includes(marker), false, `log has ${marker}`)
  }
  assert.equal(r.worker.refusals.length, 0)
})

test('credential values reach no log, Snapshot, post or answer except metadata in credential.list', async () => {
  const marks = {
    name: 'pname-marker-1a',
    notes: 'pnotes-marker-2b',
    user: 'puser-marker-3c',
    address: 'paddress-marker-4d',
    password: 'PASSWORD-MARKER-5E',
    totp: 'TOTPMARKERJBSWY3DP',
    token: 'TOKEN-MARKER-6F',
    settingName: 'SETTING_MARKER_7G',
    settingValue: 'setting-value-marker-8h',
    storeError: 'STORE-ERROR-MARKER-9I'
  }
  const secretMarks = [marks.password, marks.totp, marks.token, marks.settingValue, marks.storeError]
  const metaMarks = [marks.name, marks.notes, marks.user, marks.address, marks.settingName]
  const r = await startStoreWorker({})
  try {
    const answers: unknown[] = []
    const ask = async (name: string, input: unknown): Promise<unknown> => {
      const answer = await r.request(name, input)
      answers.push(answer)
      return answer
    }
    const seedDraft = (fields: unknown) => r.secrets.map.set('draft:0', draftJson(DRAFT_ID, fields))
    const what = (kind: 'login' | 'api_key') => kind === 'login'
      ? { kind: 'login' as const, allowedOrigins: [`https://${marks.address}.example`], username: marks.user, totp: false }
      : { kind: 'api_key' as const, allowedHosts: [`${marks.address}.example`], header: 'X-Api-Key', scheme: 'Bearer' }

    seedDraft({ kind: 'login', password: marks.password, totpSecret: marks.totp })
    const login = await ask('credential.save', {
      id: null,
      draft: loginDraft({ name: marks.name, notes: marks.notes, what: what('login') }),
      secretsId: DRAFT_ID
    }) as { ok: true; value: { id: string } }
    seedDraft({ kind: 'api_key', token: marks.token })
    const api = await ask('credential.save', {
      id: null,
      draft: apiDraft({ name: `api-${marks.name}`, notes: marks.notes, what: what('api_key') }),
      secretsId: DRAFT_ID
    }) as { ok: true; value: { id: string } }
    seedDraft({
      kind: 'env_bundle',
      values: { [marks.settingName]: marks.settingValue, OTHER: 'other' }
    })
    const env = await ask('credential.save', {
      id: null,
      draft: envDraft({
        name: `env-${marks.name}`,
        notes: marks.notes,
        what: { kind: 'env_bundle', keys: [marks.settingName, 'OTHER'] }
      }),
      secretsId: DRAFT_ID
    }) as { ok: true; value: { id: string } }
    assert.equal(login.ok && api.ok && env.ok, true)

    const listMid = await r.request('credential.list', {})

    seedDraft({ kind: 'login', password: marks.password })
    answers.push(await r.request('credential.save', {
      id: null,
      draft: loginDraft({ name: `${marks.name}/bad`, notes: marks.notes, what: what('login') }),
      secretsId: DRAFT_ID
    }))
    answers.push(await r.request('credential.save', {
      id: 'f'.repeat(32),
      draft: loginDraft({ name: 'unknown', notes: marks.notes, what: what('login') }),
      secretsId: DRAFT_ID
    }))
    r.secrets.arm({ at: 1, method: 'set', key: 'credentials', mode: 'throw', message: marks.storeError })
    answers.push(await r.request('credential.save', {
      id: null,
      draft: apiDraft({ name: `fail-${marks.name}`, notes: marks.notes, what: what('api_key') }),
      secretsId: DRAFT_ID
    }))
    r.secrets.arm(null)
    r.secrets.arm({ at: 1, method: 'set', key: 'credentials', mode: 'throw', message: marks.storeError })
    answers.push(await r.request('credential.delete', { id: api.value.id }))
    r.secrets.arm(null)
    answers.push(await r.request('credential.delete', { id: api.value.id }))
    const listFinal = await r.request('credential.list', {})
    const snapshot = await r.rig.worker.request('state.get')

    const logs = r.rig.worker.logs.join('\n')
    const posts = JSON.stringify(r.rig.worker.posts)
    const snapshots = JSON.stringify(
      r.rig.worker.posts.filter((post) => post.event === 'state.changed').map((post) => post.payload)
    ) + JSON.stringify(snapshot)
    const otherAnswers = JSON.stringify(answers)
    const listText = JSON.stringify(listMid) + JSON.stringify(listFinal)
    for (const marker of secretMarks) {
      for (const [where, text] of Object.entries({ logs, posts, snapshots, otherAnswers, listText })) {
        assert.equal(text.includes(marker), false, `${where} has ${marker}`)
      }
    }
    for (const marker of metaMarks) {
      assert.ok(listText.includes(marker), `credential.list has the metadata ${marker}`)
      for (const [where, text] of Object.entries({ logs, posts, snapshots, otherAnswers })) {
        assert.equal(text.includes(marker), false, `${where} has ${marker}`)
      }
    }
    for (const id of [login.value.id, env.value.id]) {
      for (const [where, text] of Object.entries({ logs, posts, snapshots })) {
        assert.equal(text.includes(id), false, `${where} has an id`)
      }
    }
    assert.equal(r.rig.worker.refusals.length, 0)
  } finally {
    await r.stop()
  }
})
