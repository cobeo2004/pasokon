// The New computer form for a remote computer: its hint, and what it says while one is being added.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import { done, fail } from '../../core/result.ts'
import { useFakeDocument } from '../../testing/fake-dom.ts'
import { off, press, read, seen } from '../../testing/fake-surface.ts'
import { formPage } from '../../testing/form-page.ts'
import { panelPage } from '../../testing/panel-page.ts'
import { snapshot } from '../../testing/snapshots.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

const HINT = 'Linux computers only for now.'
const TAKES = 'This can take up to a minute.'
const SAID = `Connecting… ${TAKES}`

/** An open form, filled in for this kind of computer. */
function filled(where: 'docker' | 'remote') {
  const r = formPage(fake.document)
  r.open()
  r.choose(where)
  r.fill('Box', 'https://box.example', where === 'remote' ? 'sk-1' : '')
  const hint = () => r.element.all((node) => node.id === 'pk-new-address-hint')[0]!
  /** The line about the wait, and what stands right after it. */
  const line = () => r.element.all((node) => node.className.split(' ').includes('pk-wait'))[0]!
  return { ...r, hint, line, waits: () => read(r.element, 'pk-wait') }
}

test('a hint stands under Address while the remote fields show, and the address is described by it', () => {
  const r = filled('remote')
  assert.deepEqual([r.hint().textContent, r.hint().className, seen(r.hint())], [HINT, 'pk-muted', true])
  assert.equal(r.address().getAttribute('aria-describedby'), 'pk-new-address-hint')
  assert.ok(r.address().getAttribute('aria-invalid') === null)
  assert.ok(r.token().getAttribute('aria-describedby') === null)
  r.choose('docker')
  assert.equal(seen(r.hint()), false)
})

test('with an error the address is described by both, the error first, and the hint stays', () => {
  const r = filled('remote')
  r.fill('Box', 'box.example', '')
  press(r.button('Create'))
  assert.equal(r.address().getAttribute('aria-describedby'), 'pk-new-address-error pk-new-address-hint')
  assert.equal(r.token().getAttribute('aria-describedby'), 'pk-new-token-error')
  assert.equal(seen(r.hint()), true)
  r.fill('Box', 'https://box.example', 'sk-1')
  press(r.button('Create'))
  assert.equal(r.address().getAttribute('aria-describedby'), 'pk-new-address-hint')
  assert.equal(r.token().getAttribute('aria-describedby'), null)
})

test('while a remote one is added: Connecting…, the line above the buttons, and both said once', async () => {
  for (const answer of [done({ spaceId: 's1' }), fail('backend_failed', 'The computer is not answering.')]) {
    const r = filled('remote')
    assert.deepEqual(r.waits(), [])
    press(r.button('Create'))
    assert.equal(off(r.button('Connecting…')), true)
    assert.deepEqual(r.waits(), [TAKES])
    assert.equal(r.line().className, 'pk-muted pk-wait')
    const parts = r.form().children
    assert.equal(parts[parts.indexOf(r.line()) + 1]!.className, 'pk-actions')
    press(r.button('Connecting…'))
    r.key('Enter', r.name())
    r.next({})
    assert.deepEqual([r.calls.length, r.said], [1, [SAID]])
    await r.answer(answer)
    assert.deepEqual(r.waits(), [])
    if (answer.ok) assert.deepEqual([r.said, r.unsaid], [[SAID], [SAID]])
    else {
      assert.equal(off(r.button('Create')), false)
      assert.deepEqual(r.said, [SAID, 'The computer is not answering. Enter the token again.'])
    }
  }
})

test('a Docker one still reads Creating…, with no line and nothing said', () => {
  const r = filled('docker')
  press(r.button('Create'))
  assert.equal(off(r.button('Creating…')), true)
  assert.deepEqual([r.waits(), r.said], [[], []])
})

test('which of the two it is was settled at the press, whatever the radio says afterwards', () => {
  const remote = filled('remote')
  press(remote.button('Create'))
  remote.choose('docker')
  remote.next({})
  assert.deepEqual([off(remote.button('Connecting…')), remote.waits()], [true, [TAKES]])
  const docker = filled('docker')
  press(docker.button('Create'))
  docker.choose('remote')
  docker.next({})
  assert.deepEqual([off(docker.button('Creating…')), docker.waits()], [true, []])
})

test('Cancel leaves a form that is waiting: the late answer changes nothing and takes no focus', async () => {
  for (const answer of [done({ spaceId: 's1' }), fail('backend_failed', 'Too late.')]) {
    const r = filled('remote')
    press(r.button('Create'))
    press(r.button('Cancel'))
    assert.equal(seen(r.form()), false)
    const elsewhere = fake.document.createElement('button')
    fake.document.body.append(elsewhere)
    elsewhere.focus()
    await r.answer(answer)
    assert.ok(fake.document.activeElement === elsewhere)
    assert.deepEqual([r.started, r.refusals, r.said, r.unsaid, seen(r.form())], [[], [], [SAID], [SAID], false])
    r.open()
    assert.deepEqual([off(r.button('Create')), r.waits(), r.refusal()], [false, [], []])
  }
})

test('the words leave the live region as a waiting form is cancelled, by button or by Escape', () => {
  for (const cancel of ['button', 'Escape']) {
    const r = filled('remote')
    press(r.button('Create'))
    if (cancel === 'button') press(r.button('Cancel'))
    else r.key('Escape', r.name())
    assert.deepEqual([r.said, r.unsaid], [[SAID], [SAID]], cancel)
  }
})

test('nothing is taken out for a Docker one, nor as a form that was refused is cancelled', async () => {
  const made = filled('docker')
  press(made.button('Create'))
  await made.answer(done({ spaceId: 's1' }))
  const left = filled('docker')
  press(left.button('Create'))
  press(left.button('Cancel'))
  assert.deepEqual([made.said, left.said, made.unsaid, left.unsaid], [[], [], [], []])
  const refused = filled('remote')
  press(refused.button('Create'))
  await refused.answer(fail('backend_failed', 'No.'))
  press(refused.button('Cancel'))
  assert.deepEqual([refused.said, refused.unsaid], [[SAID, 'No. Enter the token again.'], []])
})

const ASKS_AGAIN: [string, (r: ReturnType<typeof filled>) => void, string][] = [
  ['Remote address is still chosen and the token field is empty', () => {}, 'No. Enter the token again.'],
  ['a token has been typed again', (r) => void (r.token().value = 'sk-2'), 'No.'],
  ['Docker has been chosen since', (r) => r.choose('docker'), 'No.']
]

for (const [when, since, reads] of ASKS_AGAIN) {
  test(`as a refusal arrives and ${when}, it reads “${reads}”`, async () => {
    const r = filled('remote')
    press(r.button('Create'))
    since(r)
    await r.answer(fail('backend_failed', 'No.'))
    assert.deepEqual([r.refusal(), r.said.at(-1)], [[reads], reads])
  })
}

for (const cancel of ['button', 'Escape']) {
  test(`cancelled by ${cancel}, the form leaves what another part has said since in the live region`, async () => {
    const page = await panelPage(fake.document, snapshot(1))
    const news = () => page.part('pk-news').textContent
    press(page.button('New computer'))
    for (const id of ['docker', 'remote']) page.field(`pk-where-${id}`).checked = id === 'remote'
    page.field('pk-where-remote').dispatch('change')
    for (const [id, value] of [['name', 'Box'], ['address', 'https://box.example'], ['token', 'sk-1']] as const) {
      page.field(`pk-new-${id}`).value = value
    }
    press(page.button('Create'))
    assert.equal(news(), SAID)
    const failing = { id: 'path' as const, title: 'PATH', status: 'failed' as const, detail: 'Not on PATH.', fix: null, progress: null }
    await page.next({ health: { state: 'ok', checks: [failing] } })
    assert.equal(news(), '1 thing needs fixing')
    if (cancel === 'button') press(page.button('Cancel', page.part('pk-new')))
    else page.field('pk-new-name').dispatch('keydown', { key: 'Escape' })
    assert.equal(news(), '1 thing needs fixing')
  })
}
