// Opening and showing: which Space the surface takes the picture of, and what it asks of its page.

import { assert, test } from 'orca/testing'
import { done } from '../../core/result.ts'
import { settle } from '../../testing/fake-clock.ts'
import { after, rateLimit, rig } from '../../testing/surface-rig.ts'
import { snapshot, space } from '../../testing/snapshots.ts'

test('opening the surface takes the picture; what it follows afterwards does not', async () => {
  const r = rig()
  await settle()
  assert.deepEqual(r.opens(), [['app', true]])
  // The worker gives up on an open after 8 s; the default 30 s would leave a hung one on screen.
  assert.deepEqual(r.calls.find((call) => call.name === 'viewer.open')!.options, { timeoutMs: 10_000 })
  assert.equal(r.surface.space!.id, 'app')
  assert.equal(r.canvas.tabIndex, 0)
  r.change('app', { status: { kind: 'stopped' } })
  r.post()
  r.answers['state.get'] = () => snapshot(9, { spaces: [space('web')] })
  await r.surface.store.refresh()
  await settle()
  assert.deepEqual(r.opens().at(-1), ['web', false])
})

test('the tab waits for its file, and opening it still takes the picture', async () => {
  const r = rig({
    kind: 'tab',
    choose: (_snapshot, _selection, file) => ({ shownId: file ? JSON.parse(file).spaceId : null, focusedId: null, picked: false })
  })
  await settle()
  assert.equal(r.surface.file, undefined)
  assert.deepEqual(r.opens(), [])
  await r.file('{"version":1,"spaceId":"web"}')
  assert.equal(r.surface.file, '{"version":1,"spaceId":"web"}')
  assert.deepEqual(r.opens(), [['web', true]])
})

test('a Space that is not running, or a worker that is not ready, is not opened', async () => {
  const r = rig({
    spaces: [space('app', { status: { kind: 'stopped' } })],
    choose: () => ({ shownId: 'app', focusedId: null, picked: false })
  })
  await settle()
  assert.deepEqual(r.opens(), [])
  assert.equal(r.surface.space!.id, 'app')
  r.change('app', { status: { kind: 'running' } })
  r.post()
  await settle()
  assert.deepEqual(r.opens(), [['app', false]], 'by itself by now')
})

test('an ask holds only for its moment: a Space that starts later does not take the picture', async () => {
  const stopped = { status: { kind: 'stopped' as const } }
  // The tab's moment is when its file is in.
  const tab = rig({
    kind: 'tab',
    spaces: [space('app', stopped)],
    choose: (_snapshot, _selection, file) => ({ shownId: file ? 'app' : null, focusedId: null, picked: false })
  })
  await settle()
  await tab.file('{}')
  tab.change('app', { status: { kind: 'running' } })
  tab.post()
  await settle()
  assert.deepEqual(tab.opens(), [['app', false]])

  const panel = rig({ spaces: [space('app'), space('web', stopped)] })
  await settle()
  panel.surface.show('web')
  await settle()
  panel.change('web', { status: { kind: 'running' } })
  panel.post()
  await settle()
  assert.deepEqual(panel.opens(), [['app', true], ['web', false]])
})

test('showing the Space already on screen leaves nothing asked for', async () => {
  const r = rig()
  await settle()
  await r.picture()
  r.surface.show('app')
  await settle()
  r.answers['state.get'] = () => snapshot(9, { spaces: [space('web')] })
  await r.surface.store.refresh()
  await settle()
  assert.deepEqual(r.opens(), [['app', true], ['web', false]])
})

test('show takes the picture; showing the same live Space again does nothing; Show here takes it back', async () => {
  const r = rig()
  await settle()
  await r.picture()
  r.surface.show('web')
  await settle()
  assert.deepEqual(r.opens(), [['app', true], ['web', true]])
  assert.deepEqual(r.sent('viewer.close'), [{ viewerId: 'v1' }])
  await r.picture()
  r.surface.show('web')
  await settle()
  assert.equal(r.opens().length, 2)
  await r.ended('displaced')
  r.surface.showHere()
  await settle()
  assert.deepEqual(r.opens().at(-1), ['web', true])
  await r.ended('displaced')
  r.surface.show('web') // picking it again is asking for it
  await settle()
  assert.equal(r.opens().length, 4)
})

test('openExternal reaches Orca in the same tick as the press', async () => {
  const r = rig()
  void r.surface.openExternal('http://127.0.0.1:9/x')
  assert.deepEqual(r.external, ['http://127.0.0.1:9/x'])
})

test('the idle minutes come from the setting, and are unknown when it cannot be read', async () => {
  const r = rig()
  await settle()
  assert.equal(r.surface.idleMinutes, null)
  await r.setting(45)
  assert.equal(r.surface.idleMinutes, 45)
  for (const wrong of [0, 1.5, '30']) {
    await r.setting(wrong)
    assert.equal(r.surface.idleMinutes, null)
  }
})

test('onChange is told of a new Snapshot and of the picture, not of every frame', async () => {
  const r = rig()
  await settle()
  await r.picture()
  const before = r.changes()
  await r.picture()
  await r.picture()
  assert.equal(r.changes(), before)
  r.change('app', { name: 'renamed' })
  r.post()
  assert.ok(r.changes() > before)
})

test('leaving the page closes the viewer and stops everything', async () => {
  const r = rig()
  await settle()
  await r.picture()
  for (const run of r.listeners.get('pagehide')!) run()
  await r.clock.advance(60_000)
  assert.deepEqual(r.sent('viewer.close'), [{ viewerId: 'v1' }])
  assert.equal(r.sent('viewer.heartbeat').length, 0)
  assert.equal(r.clock.pending(), 0)
  assert.deepEqual([...r.listeners.values()].map((set) => set.size).filter(Boolean), [])
})

test('disposed while pasokon has only just stopped being ready, it leaves no timer for the 3 s', async () => {
  const r = rig()
  await settle()
  r.answers['state.get'] = () => snapshot(9, { spaces: [space('app')], health: { state: 'blocked', checks: [] } })
  await r.surface.store.refresh()
  await settle()
  assert.equal(r.surface.settling, true)
  r.surface.dispose()
  assert.equal(r.clock.pending(), 0)
})

test('what the person asked for by opening the surface lasts 2 s, however late the first answer is', async () => {
  for (const [late, takes] of [[1900, true], [3000, false]] as const) {
    const r = rig()
    const get = r.answers['state.get']!
    r.answers['state.get'] = () => after(r, late, () => get(undefined))
    await r.clock.advance(late)
    await settle()
    assert.deepEqual(r.opens(), [['app', takes]], `answered at ${late} ms`)
  }
  const tab = rig({ kind: 'tab', choose: (_snapshot, _selection, file) => ({ shownId: file ? 'app' : null, focusedId: null, picked: false }) })
  await tab.clock.advance(2500)
  await tab.file('{}')
  assert.deepEqual(tab.opens(), [['app', false]], 'the tab counts from when it was made')
})

test('a retried open counts the 2 s from when the person asked, not from the first try', async () => {
  const r = rig()
  const get = r.answers['state.get']!
  r.answers['state.get'] = () => after(r, 1500, () => get(undefined))
  r.answers['viewer.open'] = rateLimit(1000)
  await r.clock.advance(1500)
  r.answers['viewer.open'] = () => done({ viewerId: 'v1' })
  await r.clock.advance(1000)
  assert.deepEqual(r.opens(), [['app', true], ['app', false]])
})

test('a new computer is given 60 s, and what a computer is asked to do the usual time', async () => {
  const r = rig()
  await settle()
  r.answers['space.create'] = () => done({ spaceId: 'far' })
  r.answers['space.run'] = () => done(null)
  const source = { kind: 'remote', url: 'https://box.example', token: 't' } as const
  await r.surface.request('space.create', { name: 'Box', workspaceId: null, source })
  await r.surface.request('space.run', { spaceId: 'app', op: 'start' })
  const options = (name: string) => r.calls.find((call) => call.name === name)!.options
  assert.deepEqual([options('space.create'), options('space.run')], [{ timeoutMs: 60_000 }, undefined])
})

test('project requests give run 20 s, output 10 s and port 30 s', async () => {
  const r = rig()
  await settle()
  const names = ['project.run', 'project.output', 'project.port'] as const
  for (const name of names) r.answers[name] = () => done(null)
  for (const name of names) await r.surface.request(name, { spaceId: 'app' } as never)
  assert.deepEqual(
    names.map((name) => r.calls.find((call) => call.name === name)!.options),
    [{ timeoutMs: 20_000 }, { timeoutMs: 10_000 }, { timeoutMs: 30_000 }]
  )
})
