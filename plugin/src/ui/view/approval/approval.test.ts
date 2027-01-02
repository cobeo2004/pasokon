// What the card of an approval shows and what its buttons send.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import { fail, done } from '../../core/result.ts'
import { approvalRig } from '../../testing/approval-rig.ts'
import { useFakeDocument } from '../../testing/fake-dom.ts'
import { holds, off, press, seen, withClass } from '../../testing/fake-surface.ts'
import { approval, snapshot } from '../../testing/snapshots.ts'
import { waitsUntil } from '../words.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

const long = (id: string, extra = '') => approval({ id, target: { kind: 'command', text: `${'x'.repeat(200)}${extra}!` } })

test('with no vault, or none waiting, there is no card', async () => {
  const it = approvalRig(fake.document)
  assert.equal(it.seen(), false)
  it.store.snapshot = snapshot(9)
  it.card.update()
  assert.equal(it.seen(), false)
  it.see([])
  assert.equal(it.seen(), false)
  assert.deepEqual(it.said, [])
})

test('a card shows what is asked, is named by its title and takes no focus', () => {
  const it = approvalRig(fake.document)
  const focus = fake.document.activeElement
  it.see([approval()])
  assert.equal(it.seen(), true)
  assert.equal(it.title().textContent, 'An agent on Build box asks to use a credential')
  assert.equal(it.root.getAttribute('aria-labelledby'), it.title().id)
  assert.equal(it.title().tabIndex, -1)
  assert.equal(it.text('pk-approval-values'), 'CredentialStaging loginAddresshttps://staging.example.comCalls itselfClaude')
  assert.equal(it.text('pk-approval-waits'), waitsUntil(900_000, 'en-AU'))
  assert.equal(it.text('pk-approval-session'), 'For this session means until pasokon restarts, for this address only.')
  assert.deepEqual(it.root.all((node) => node.tagName === 'button' && seen(node)).map((node) => node.textContent), [
    'Deny',
    'Allow once',
    'Allow for this session'
  ])
  assert.equal(withClass(it.root, 'pk-approval-count').length, 0)
  assert.equal(fake.document.activeElement === focus, true, 'nothing took the focus')
})

test('the target is a box of its own that the keyboard reaches, named by its word', () => {
  const it = approvalRig(fake.document)
  it.see([approval({ target: { kind: 'command', text: 'npm test' } })])
  const box = withClass(it.root, 'pk-approval-target')[0]!
  assert.deepEqual([box.tabIndex, box.getAttribute('role')], [0, 'group'])
  const word = it.root.all((node) => node.id === box.getAttribute('aria-labelledby'))[0]!
  assert.equal(word.textContent, 'Command')
})

test('what an agent wrote is text and nothing else', () => {
  const it = approvalRig(fake.document)
  const markup = '<a href="https://example.com">Allow</a>'
  it.see([approval({ agentLabel: markup, target: { kind: 'command', text: markup } })])
  assert.equal(it.text('pk-approval-target'), markup)
  assert.equal(it.root.all((node) => node.tagName === 'a').length, 0)
})

test('each approval is said once, with neither what the agent calls itself nor the target', () => {
  const it = approvalRig(fake.document)
  it.see([approval()])
  it.see([approval()])
  it.see([approval(), approval({ id: 'a2', askedAt: 2_000 })])
  assert.deepEqual(it.said, ['An agent on Build box asks to use Staging login'])
  assert.equal(it.text('pk-approval-count'), '1 of 2')
})

test('each button sends its own answer, once', async () => {
  for (const [label, answer] of [['Deny', 'deny'], ['Allow once', 'once'], ['Allow for this session', 'session']] as const) {
    const it = approvalRig(fake.document)
    await it.ready([approval()])
    const pressed = it.button(label)
    press(pressed)
    press(pressed)
    assert.deepEqual(it.sent(), [{ approvalId: 'a1', answer }], label)
    assert.deepEqual(it.on(), [], 'all off while it is on its way')
    it.card.dispose()
    it.root.remove()
  }
})

test('once the answer is taken the card goes, though the Snapshot still has the approval', async () => {
  const it = approvalRig(fake.document)
  await it.ready([approval()])
  it.press('Allow once')
  assert.ok(it.button('Allowing…'))
  await it.answer(done(null))
  assert.equal(it.seen(), false)
  it.see([approval()])
  assert.equal(it.seen(), false)
})

test('a refusal is shown and said once, and the buttons come back', async () => {
  const it = approvalRig(fake.document)
  await it.ready([approval()])
  it.press('Deny')
  await it.answer(fail('backend_failed', 'The desktop did not answer.'))
  assert.equal(it.text('pk-approval-refused'), 'The desktop did not answer.')
  assert.deepEqual(it.on(), ['Deny', 'Allow once', 'Allow for this session'])
  it.see([approval()])
  assert.deepEqual(it.said.slice(1), ['The desktop did not answer.'])
  await it.later()
  it.press('Deny')
  assert.equal(it.text('pk-approval-refused'), null, 'gone with the next press')
})

test('an answer that is never answered says so', async () => {
  const it = approvalRig(fake.document)
  await it.ready([approval()])
  it.press('Allow once')
  await it.answer(Promise.reject(new Error('made-up timeout')))
  assert.equal(it.text('pk-approval-refused'), "pasokon didn't answer. Try again.")
  assert.deepEqual(it.on(), ['Deny', 'Allow once', 'Allow for this session'])
})

test('an answer to one that had ended shows it as ended', async () => {
  const it = approvalRig(fake.document)
  await it.ready([approval()])
  it.press('Allow once')
  await it.answer(fail('approval_ended', 'That question has ended.'))
  assert.equal(it.text('pk-approval-ended'), 'That question has ended.')
  assert.equal(withClass(it.root, 'pk-approval-title').length, 0)
  assert.equal(it.on().length, 0)
})

test('both Allow buttons are off until the whole of a long target has been asked for', async () => {
  const it = approvalRig(fake.document)
  await it.ready([long('a1')])
  assert.deepEqual(it.on(), ['Show all', 'Deny'])
  assert.equal(it.text('pk-approval-why'), 'Look at the whole text first.')
  assert.equal(it.text('pk-approval-target')!.includes('… 21 characters left out …'), true)
  it.press('Allow once')
  assert.deepEqual(it.sent(), [])
  it.press('Show all')
  assert.equal(it.text('pk-approval-target'), `${'x'.repeat(200)}!`)
  assert.deepEqual(it.on(), ['Deny', 'Allow once', 'Allow for this session'])
})

test('and the next long one again', async () => {
  const it = approvalRig(fake.document)
  await it.ready([long('a1')])
  it.press('Show all')
  await it.ready([long('a2')])
  assert.deepEqual(it.on(), ['Show all', 'Deny'])
})

test('an approval that changes under the same id has to be looked at again', async () => {
  const it = approvalRig(fake.document)
  await it.ready([long('a1')])
  it.press('Show all')
  await it.ready([long('a1', 'y')])
  assert.deepEqual(it.on(), ['Show all', 'Deny'])
})

test('nothing of the whole text, and nothing the agent calls itself, is put where it is not read', () => {
  const it = approvalRig(fake.document)
  it.see([approval({ agentLabel: 'made-up-label', target: { kind: 'command', text: `${'x'.repeat(130)}made-up-hidden${'y'.repeat(100)}` } })])
  assert.equal(holds(it.root, 'made-up-hidden'), false, 'what is left out is not on the page')
  const labelled = it.root.all((node) => node.textContent === 'made-up-label' && node.children.length === 0)
  assert.equal(labelled.length, 1)
})

test('off is said without taking the focus from the button', () => {
  const it = approvalRig(fake.document)
  it.see([long('a1')])
  assert.equal(off(it.button('Allow once')), true)
  assert.equal(it.button('Allow once').disabled, undefined)
})
