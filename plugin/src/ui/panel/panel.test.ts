// How the panel joins its parts, on the whole panel: what stays on show and what is only heard when
// an answer is late, and where the focus goes when a part closes or leaves.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import type { Orphan, Space } from '../../protocol.ts'
import { done, fail } from '../core/result.ts'
import { useFakeDocument } from '../testing/fake-dom.ts'
import { press, withClass } from '../testing/fake-surface.ts'
import { panelPage } from '../testing/panel-page.ts'
import { snapshot, space } from '../testing/snapshots.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

type Page = Awaited<ReturnType<typeof panelPage>>

const orphan: Orphan = { runtimeId: 'r1', backend: 'docker', label: 'pasokon-old', createdAt: null, running: true, workspaceName: null }
const made = space('new', { name: 'Scratch', workspace: { id: 'ws-app', name: 'app' } })

/** Each way the person asks for a computer to be made or brought back. */
const ASKS: Record<string, { spaces: Space[]; ask: (page: Page) => void }> = {
  Create: {
    spaces: [space('web'), space('bot')],
    ask: (page) => {
      press(page.button('New computer'))
      page.field('pk-new-name').value = 'Scratch'
      press(page.button('Create'))
    }
  },
  'Re-attach': { spaces: [space('web'), space('bot')], ask: (page) => press(page.button('Re-attach')) },
  // Nothing runs, so none is chosen and the workspace's own can be asked for.
  'Start one': {
    spaces: [space('web', { status: { kind: 'stopped' } }), space('bot', { status: { kind: 'stopped' } })],
    ask: (page) => press(page.button('Start one'))
  }
}

for (const [how, { spaces, ask }] of Object.entries(ASKS)) {
  for (const picked of [false, true]) {
    const name = `${how}: ${picked ? 'a computer picked before the answer stays on show' : 'with nothing picked, the new computer is shown'}`
    test(name, async () => {
      const focused = { id: 'ws-app', name: 'app', local: true }
      const page = await panelPage(fake.document, snapshot(1, { spaces, orphans: [orphan], focused }))
      ask(page)
      assert.equal(page.calls.length, 1)
      if (picked) page.pick('bot')
      await page.answer(done({ spaceId: 'new' }))
      await page.next({ spaces: [...spaces, made], orphans: [] })
      assert.equal(page.shown(), picked ? 'bot' : 'Scratch')
    })
  }
}

/** Start one refused for room, and Start app pressed in the list that opens, still unanswered. */
async function triedAgain() {
  const stopped = { status: { kind: 'stopped' } as const }
  const focused = { id: 'ws-app', name: 'app', local: true }
  const running = { count: 1, max: 2 }
  const page = await panelPage(fake.document, snapshot(1, { spaces: [space('web', stopped), space('bot', stopped)], focused, running }))
  press(page.button('Start one'))
  await page.answer(fail('not_enough_memory', 'Short of 2 GB.'))
  press(page.button('Start app', page.part('pk-room')))
  return page
}

const said = (page: Page) => page.part('pk-news').textContent

for (const [code, what] of [['not_enough_memory', 'for room'], ['backend_failed', 'for another reason']] as const) {
  test(`Start app refused ${what} after its list was closed: it stays closed and takes no focus`, async () => {
    const page = await triedAgain()
    press(page.button('Close', page.part('pk-room')))
    const elsewhere = page.button('New computer')
    elsewhere.focus()
    await page.answer(fail(code, 'Late.'))
    assert.equal(page.body.all((node) => node.className.includes('pk-room'))[0]!.hidden, true)
    assert.equal(fake.document.activeElement, elsewhere)
    assert.equal(said(page), 'Late.')
  })
}

test('Start app refused after a newer refusal took the list: the newer one stays, and the late one is heard', async () => {
  const page = await triedAgain()
  page.pick('web')
  press(page.button('Start', page.part('pk-shown')))
  await page.answer(fail('space_limit_reached', 'Two are running.'), 1) // web's Start, asked last
  await page.answer(fail('not_enough_memory', 'Late.'))
  const room = page.part('pk-room')
  assert.ok(page.button('Start web', room), 'the list is still about web')
  assert.equal(page.button('Start app', room), undefined)
  assert.equal(said(page), 'Late.')
})

test('a Start one that works leaves a list about another workspace as it is', async () => {
  const stopped = { status: { kind: 'stopped' } as const }
  const running = { count: 1, max: 2 }
  const page = await panelPage(fake.document, snapshot(1, { spaces: [space('web', stopped)], focused: { id: 'ws-app', name: 'app', local: true }, running }))
  press(page.button('Start one'))
  await page.next({ focused: { id: 'ws-docs', name: 'docs', local: true } })
  press(page.button('Start one'))
  await page.answer(fail('not_enough_memory', 'Short.'), 1) // the one for docs
  await page.answer(done({ spaceId: 'new' })) // the one for app
  assert.ok(page.button('Start docs', page.part('pk-room')))
})

test('the New computer form sent from its field has its refusal for room take the focus', async () => {
  const running = { count: 2, max: 2 }
  const page = await panelPage(fake.document, snapshot(1, { spaces: [space('web'), space('bot')], running }))
  press(page.button('New computer'))
  const name = page.field('pk-new-name')
  name.value = 'Scratch'
  name.focus()
  name.dispatch('keydown', { key: 'Enter' })
  await page.answer(fail('space_limit_reached', 'Two are running.'))
  // Compared as booleans: a failed comparison of two fake elements takes a minute to print.
  assert.ok(fake.document.activeElement === withClass(page.part('pk-room'), 'pk-part-heading')[0])
})

const roomIsHidden = (page: Page) => page.body.all((node) => node.className.includes('pk-room'))[0]!.hidden

test('Cancel in the New computer form closes the No room list its refusal opened', async () => {
  const running = { count: 2, max: 2 }
  const page = await panelPage(fake.document, snapshot(1, { spaces: [space('web'), space('bot')], running }))
  press(page.button('New computer'))
  page.field('pk-new-name').value = 'Scratch'
  press(page.button('Create'))
  await page.answer(fail('space_limit_reached', 'Two are running.'))
  assert.equal(roomIsHidden(page), false)
  press(page.button('Cancel', page.part('pk-new')))
  assert.equal(roomIsHidden(page), true)
})

const blocked = { state: 'blocked', checks: [] } as const

for (const [where, status, part] of [
  ['the shown computer', { kind: 'running' }, 'pk-shown'],
  ['the list, with none shown', { kind: 'stopped' }, 'pk-computers']
] as const) {
  test(`Setup finishing while it has the focus sends it to ${where}`, async () => {
    const spaces = [space('web', { status })]
    const page = await panelPage(fake.document, snapshot(1, { spaces, health: { ...blocked, checks: [] } }))
    page.button('Check again').focus()
    await page.next({ health: { state: 'ok', checks: [] } })
    assert.ok(page.part(part).contains(fake.document.activeElement))
  })
}

test('the last left-over going while it has the focus sends it to the computers', async () => {
  const page = await panelPage(fake.document, snapshot(1, { spaces: [space('web')], orphans: [orphan] }))
  press(page.button('Delete…', page.part('pk-left')))
  await page.next({ orphans: [] })
  assert.ok(page.part('pk-computers').contains(fake.document.activeElement))
})

test('Close in the No room list gives the focus to the open logs when no computer is on show', async () => {
  const page = await panelPage(fake.document, snapshot(1, { spaces: [space('web')] }))
  page.pick('web')
  press(page.button('More'))
  press(page.body.all((node) => node.tagName === 'button' && node.textContent!.startsWith('Logs'))[0]!)
  // The picture's own request is the oldest, and stays unanswered.
  await page.answer(done({ lines: ['one'], truncated: false }), 1)
  // Its workspace has no computer and nothing runs, so none is chosen, and the logs stay open.
  const spaces = [space('web', { status: { kind: 'stopped' } })]
  await page.next({ spaces, focused: { id: 'ws-new', name: 'new', local: true } })
  assert.equal(page.shown(), null)
  press(page.button('Start one'))
  // With the focus on nothing as the refusal arrives, the list has nowhere to give it back to.
  fake.document.activeElement = fake.document.body
  await page.answer(fail('not_enough_memory', 'Short.'), 1)
  assert.ok(fake.document.activeElement === withClass(page.part('pk-room'), 'pk-part-heading')[0])
  press(page.button('Close', page.part('pk-room')))
  assert.ok(page.part('pk-logs').contains(fake.document.activeElement))
})

for (const how of ['Cancel', 'Escape']) {
  test(`${how} in the New computer form while pasokon is not ready sends the focus to Setup`, async () => {
    const page = await panelPage(fake.document, snapshot(1, { spaces: [space('web')] }))
    press(page.button('New computer'))
    await page.next({ health: { ...blocked, checks: [] } })
    if (how === 'Cancel') press(page.button('Cancel', page.part('pk-new')))
    else page.field('pk-new-name').dispatch('keydown', { key: 'Escape' })
    assert.ok(fake.document.activeElement === withClass(page.part('pk-setup'), 'pk-part-heading')[0])
  })
}

for (const [first, last] of [['Create', 'Start one'], ['Start one', 'Create']] as const) {
  test(`${first}, then ${last}: the computer asked for last is shown, though its answer comes first`, async () => {
    const { spaces } = ASKS['Start one']!
    const focused = { id: 'ws-app', name: 'app', local: true }
    const page = await panelPage(fake.document, snapshot(1, { spaces, focused }))
    ASKS[first]!.ask(page)
    ASKS[last]!.ask(page)
    const ids = { Create: 'form', 'Start one': 'own' }
    await page.answer(done({ spaceId: ids[last] }), 1)
    await page.answer(done({ spaceId: ids[first] }))
    const form = space('form', { name: 'Scratch', workspace: null })
    const own = space('own', { name: 'Own', workspace: { id: 'ws-app', name: 'app' } })
    await page.next({ spaces: [...spaces, form, own] })
    assert.equal(page.shown(), last === 'Create' ? 'Scratch' : 'Own')
  })
}

test('Close in the No room list goes back into the refused New computer form, on another computer too', async () => {
  const running = { count: 2, max: 2 }
  const page = await panelPage(fake.document, snapshot(1, { spaces: [space('web'), space('bot')], running }))
  press(page.button('New computer'))
  page.field('pk-new-name').value = 'Scratch'
  const create = page.button('Create')
  press(create)
  await page.answer(fail('space_limit_reached', 'Two are running.'))
  page.pick('bot')
  await page.next({})
  press(page.button('Close', page.part('pk-room')))
  assert.ok(fake.document.activeElement === create)
})

const setupHeading = (page: Page) => withClass(page.part('pk-setup'), 'pk-part-heading')[0]!

test('a No room list closing by itself while pasokon is not ready rests the focus on Setup, not on a hidden name', async () => {
  const page = await panelPage(fake.document, snapshot(1, { spaces: [space('web'), space('bot')] }))
  press(page.button('More'))
  press(page.button('Restart', page.part('pk-shown')))
  // The picture's own request is the oldest, and stays unanswered.
  await page.answer(fail('not_enough_memory', 'Short.'), 1)
  assert.ok(page.part('pk-room').contains(fake.document.activeElement))
  await page.next({ health: { ...blocked, checks: [] } })
  await page.next({ spaces: [space('bot')] })
  assert.equal(roomIsHidden(page), true)
  assert.ok(fake.document.activeElement === setupHeading(page))
})

test('another computer on show while pasokon is not ready, and its name hidden, rests the focus on Setup', async () => {
  const app = space('app', { workspace: { id: 'ws-app', name: 'app' } })
  const docs = space('docs', { workspace: { id: 'ws-docs', name: 'docs' } })
  const page = await panelPage(fake.document, snapshot(1, { spaces: [app, docs], focused: { id: 'ws-app', name: 'app', local: true } }))
  page.button('Take Control').focus()
  await page.next({ health: { ...blocked, checks: [] }, focused: { id: 'ws-docs', name: 'docs', local: true } })
  assert.ok(fake.document.activeElement === setupHeading(page))
})

test('Create answered after pasokon stopped being ready sends the focus to Setup', async () => {
  const page = await panelPage(fake.document, snapshot(1, { spaces: [space('web')] }))
  press(page.button('New computer'))
  page.field('pk-new-name').value = 'Scratch'
  press(page.button('Create'))
  await page.next({ health: { ...blocked, checks: [] } })
  await page.answer(done({ spaceId: 'new' }))
  assert.ok(fake.document.activeElement === setupHeading(page))
})
