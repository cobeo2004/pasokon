// The stand-in's questions, session approvals and left-over credentials. Secrets are made up, and one
// is looked at only as a boolean.

import { afterEach, assert, test } from 'orca/testing'
import type { Result, Vault } from '../src/protocol.ts'
import { APPROVAL_SCENARIOS } from './approval-scenarios.ts'
import { start, stopWorker } from './worker/rig.ts'

afterEach(stopWorker)

const codeOf = (answer: Result<unknown>) => (answer.ok ? 'ok' : answer.error.code)

async function standIn(scenario: string, options?: { keyed: boolean }) {
  const f = await start(options)
  await f.w.request('fixture.set', { name: scenario })
  const vault = async (): Promise<Vault> => (await f.state()).vault!
  const asking = async () => (await vault()).approvals
  const list = async () => {
    const answer = await f.w.request('credential.list', {} as never)
    assert.ok(answer.ok)
    return answer.value.credentials
  }
  const answer = (approvalId: string, answer: 'once' | 'session' | 'deny') =>
    f.w.request('credential.answer', { approvalId, answer } as never)
  const act = (input: object) => f.w.request('fixture.act', input as never)
  const secrets = () => f.w.host.data().secrets as Record<string, string | undefined>
  return { ...f, vault, asking, list, answer, act, secrets }
}

test('each scenario asks about a computer it has and a credential its store holds', async () => {
  const f = await standIn('agent-working')
  for (const name of Object.keys(APPROVAL_SCENARIOS)) {
    await f.w.request('fixture.set', { name })
    const ids = (await f.list()).map((c) => c.id)
    const spaces = (await f.state()).spaces.map((s) => s.id)
    for (const approval of await f.asking()) {
      assert.ok(spaces.includes(approval.spaceId) && ids.includes(approval.credential.id), name)
    }
    assert.equal((await f.asking()).length > 0, name.startsWith('approval-'), name)
  }
  await f.w.request('fixture.set', { name: 'approval-long-command' })
  assert.equal((await f.asking())[0]!.target.text.length, 8192)
  await f.w.request('fixture.set', { name: 'approval-three' })
  assert.deepEqual((await f.asking()).map((a) => a.spaceId), ['app', 'docs', 'bot'])
  await f.w.request('fixture.set', { name: 'approval-markup' })
  const [marked] = await f.asking()
  assert.ok([marked!.agentLabel, marked!.target.text, marked!.credential.name].every((text) => text.includes('<')))
  assert.ok((await f.state()).spaces.some((s) => s.name.includes('<')))
  await f.w.request('fixture.set', { name: 'vault-grants' })
  assert.equal((await f.vault()).grants, 3)
  await f.w.request('fixture.set', { name: 'vault-left-over' })
  const [left] = (await f.vault()).leftOver
  assert.equal((await f.list()).filter((c) => c.workspace?.id === left!.workspaceId).length, left!.count)
})

test('another scenario raises the rev of the list, so an open view asks again', async () => {
  const f = await standIn('vault-some')
  for (const name of ['vault-empty', 'vault-some']) {
    const before = (await f.vault()).rev
    await f.w.request('fixture.set', { name })
    assert.ok((await f.vault()).rev > before, name)
  }
})

test('an answer ends its question, and only for the session leaves a grant', async () => {
  const f = await standIn('approval-three')
  const [first, second, third] = (await f.asking()).map((a) => a.id)
  assert.equal(codeOf(await f.answer(first!, 'once')), 'ok')
  assert.equal(codeOf(await f.answer(second!, 'deny')), 'ok')
  assert.equal((await f.vault()).grants, 0)
  assert.equal(codeOf(await f.answer(third!, 'session')), 'ok')
  assert.deepEqual([(await f.vault()).grants, (await f.asking()).length], [1, 0])
  assert.equal(codeOf(await f.answer(third!, 'session')), 'approval_ended')
  assert.equal((await f.vault()).grants, 1)
  assert.equal(codeOf(await f.w.request('credential.revoke')), 'ok')
  assert.equal((await f.vault()).grants, 0)
})

test('an answer without the page key changes nothing', async () => {
  const f = await standIn('approval-login', { keyed: false })
  const [first] = await f.asking()
  assert.equal(codeOf(await f.answer(first!.id, 'once')), 'not_from_page')
  assert.equal((await f.asking()).length, 1)
})

test('one asked by an act ends by its time, by approval_end, or by Take Control of its computer', async () => {
  const f = await standIn('vault-some')
  const posts = f.w.posts.length
  assert.equal(codeOf(await f.act({ do: 'approval', spaceId: 'app', label: 'Codex', target: 'https://made-up.example', lastsMs: 2000 })), 'ok')
  const [asked] = await f.asking()
  assert.deepEqual([asked!.agentLabel, asked!.target, asked!.expiresAt - asked!.askedAt], ['Codex', { kind: 'origin', text: 'https://made-up.example' }, 2000])
  assert.ok(f.w.posts.length > posts)
  await f.clock.advance(1999)
  assert.equal((await f.asking()).length, 1)
  await f.clock.advance(1)
  assert.equal((await f.asking()).length, 0)

  await f.act({ do: 'approval', spaceId: 'app' })
  const id = (await f.asking())[0]!.id
  assert.equal(codeOf(await f.act({ do: 'approval_end', id })), 'ok')
  assert.equal(codeOf(await f.act({ do: 'approval_end', id })), 'approval_ended')

  await f.act({ do: 'approval', spaceId: 'app' })
  await f.act({ do: 'approval', spaceId: 'bot' })
  await f.w.request('lease.take', { spaceId: 'app' })
  assert.deepEqual((await f.asking()).map((a) => a.spaceId), ['bot'])
  assert.equal(codeOf(await f.act({ do: 'approval', spaceId: 'nowhere' })), 'space_not_found')
  assert.equal(codeOf(await f.act({ do: 'approval', spaceId: 'app', credentialId: 'none' })), 'credential_not_found')
})

test('a save or delete of a credential ends its question and its session approvals', async () => {
  const f = await standIn('vault-some')
  const [first, second] = await f.list()
  for (const credentialId of [first!.id, first!.id, second!.id]) await f.act({ do: 'approval', spaceId: 'app', credentialId })
  await f.answer((await f.asking())[0]!.id, 'session')
  const draft = { name: 'Renamed', notes: '', workspaceId: first!.workspace?.id ?? null, policy: first!.policy, what: first!.what }
  assert.equal(codeOf(await f.w.request('credential.save', { id: first!.id, draft, secretsId: null } as never)), 'ok')
  assert.deepEqual((await f.asking()).map((a) => a.credential.id), [second!.id])
  assert.equal((await f.vault()).grants, 0)
  assert.equal(codeOf(await f.w.request('credential.delete', { id: second!.id } as never)), 'ok')
  assert.equal((await f.asking()).length, 0)
})

test('keep takes the question and leaves the credentials; delete takes both', async () => {
  const f = await standIn('vault-left-over')
  const [left] = (await f.vault()).leftOver
  const theirs = (await f.list()).filter((c) => c.workspace?.id === left!.workspaceId)
  const ask = (op: 'keep' | 'delete', workspaceId = left!.workspaceId) =>
    f.w.request('credential.leftOver', { workspaceId, op } as never)
  assert.equal(codeOf(await ask('keep', 'ws-none')), 'invalid_input')
  assert.equal(codeOf(await ask('keep')), 'ok')
  assert.deepEqual([(await f.vault()).leftOver, (await f.list()).length], [[], 5])

  await f.act({ do: 'left_over', workspaceId: left!.workspaceId, name: left!.workspaceName, count: 2 })
  assert.equal((await f.vault()).leftOver.length, 1)
  const rev = (await f.vault()).rev
  assert.equal(codeOf(await ask('delete')), 'ok')
  assert.deepEqual([(await f.vault()).leftOver, (await f.list()).length], [[], 3])
  assert.ok(theirs.every((c) => f.secrets()[`credential:${c.id}`] === undefined))
  assert.ok((await f.vault()).rev > rev)
  await f.act({ do: 'left_over', workspaceId: 'ws-old', name: 'old', count: 1 })
  await f.act({ do: 'left_over', workspaceId: 'ws-old', name: 'old', count: 0 })
  assert.deepEqual((await f.vault()).leftOver, [])
})
