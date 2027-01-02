// The bridge's calls of the secret store and the limits of the credential requests, and that the
// surface offers the vault over them. Every value here is made up.

import { assert, test } from 'orca/testing'
import type { StoredDraft } from '../../../protocol.ts'
import { fakeClock, settle } from '../../testing/fake-clock.ts'
import { rig } from '../../testing/surface-rig.ts'
import { createBridge } from './bridge.ts'

/** What Orca might say, which names the key and quotes what it holds. */
const ORCAS = 'EACCES draft:0 made-up-secret-text'

function setUp(secrets: Record<string, (...args: string[]) => Promise<unknown>>) {
  const clock = fakeClock()
  const asked: [string, unknown, unknown][] = []
  const plugin = {
    request: (name: string, input: unknown, options: unknown) => (asked.push([name, input, options]), Promise.resolve(null))
  }
  return { clock, asked, bridge: createBridge({ secrets, plugin } as never, clock.setTimer) }
}

const CALLS = ['readSecret', 'writeSecret', 'deleteSecret'] as const
const run = (bridge: ReturnType<typeof createBridge>, call: (typeof CALLS)[number]) =>
  call === 'writeSecret' ? bridge.writeSecret('draft:0', 'made-up-secret-text') : bridge[call]('draft:0')

/** The words a call rejects with, or null when it did not. */
async function why(made: Promise<unknown>): Promise<string | null> {
  return made.then(() => null, (error: Error) => error.message)
}

test('the three calls reach orca.secrets with their key and value', async () => {
  const seen: string[][] = []
  const { bridge } = setUp({
    get: async (...args) => (seen.push(['get', ...args]), 'made-up-held'),
    set: async (...args) => void seen.push(['set', ...args]),
    delete: async (...args) => void seen.push(['delete', ...args])
  })
  assert.ok((await bridge.readSecret('credential:c1')) === 'made-up-held')
  await bridge.writeSecret('draft:1', 'made-up-text')
  await bridge.deleteSecret('draft:1')
  assert.deepEqual(seen.map(([call, key]) => `${call} ${key}`), ['get credential:c1', 'set draft:1', 'delete draft:1'])
})

test('a call Orca refuses rejects with words of ours: not Orca’s, and nothing the key holds', async () => {
  const refuse = () => Promise.reject(new Error(ORCAS))
  const { bridge } = setUp({ get: refuse, set: refuse, delete: refuse })
  for (const call of CALLS) assert.equal(await why(run(bridge, call)), "Orca's secret store did not answer.", call)
})

test('a call Orca never answers is given up after 5 s, with the same words', async () => {
  const never = () => new Promise(() => {})
  const { bridge, clock } = setUp({ get: never, set: never, delete: never })
  for (const call of CALLS) {
    let said: string | null = null
    void why(run(bridge, call)).then((words) => (said = words))
    await clock.advance(4_999)
    assert.equal(said, null, call)
    await clock.advance(1)
    assert.equal(said, "Orca's secret store did not answer.", call)
  }
})

test('listing, saving and deleting credentials, and answering for one, are given up after 10 s', () => {
  const { bridge, asked } = setUp({})
  for (const name of ['credential.list', 'credential.save', 'credential.delete', 'credential.answer']) void bridge.request(name as 'state.get')
  assert.deepEqual(asked.map(([, , options]) => options), Array(4).fill({ timeoutMs: 10_000 }))
})

test('the surface offers the vault: a draft carries the wall clock and a random id', async () => {
  const r = rig()
  await settle()
  const before = Date.now()
  const id = await r.surface.vault.putDraft({ kind: 'api_key', token: 'made-up-token' })
  assert.ok(/^[0-9a-f]{32}$/.test(id!), 'an id of 32 hex characters')
  const draft = JSON.parse(r.secrets.get('draft:0')!) as StoredDraft
  assert.ok(draft.at >= before && draft.at <= Date.now(), 'the time of day, not the page’s own clock')
  assert.ok((await r.surface.vault.putDraft({ kind: 'api_key', token: 'made-up-token' })) !== id, 'another id each time')
  r.surface.dispose()
})

test('a write that works after it was given up says so once, and one in time does not', async () => {
  let land = () => {}
  const { bridge, clock } = setUp({ set: () => new Promise<void>((resolve) => (land = resolve)) })
  let late = 0
  const first = why(bridge.writeSecret('draft:0', 'made-up-secret-text', () => late++))
  await clock.advance(5_000)
  assert.deepEqual([await first, late], ["Orca's secret store did not answer.", 0])
  land()
  await settle()
  assert.equal(late, 1)
  const second = bridge.writeSecret('draft:0', 'made-up-secret-text', () => late++)
  await settle()
  land()
  await second
  assert.equal(late, 1)
})
