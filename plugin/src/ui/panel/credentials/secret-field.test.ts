// A secret field: what it shows, what Show and Hide do, what may be pasted into it and what the form
// is told about it. Every value here is made up, and no assertion prints one.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import { useFakeDocument } from '../../testing/fake-dom.ts'
import { off, seen } from '../../testing/fake-surface.ts'
import { secretRig, type SecretRig } from '../../testing/secret-rig.ts'
import { withoutSpaces } from './totp.ts'

const SAVED = 'made-up-saved'
const TYPED = 'made-up-typed'
let page: ReturnType<typeof useFakeDocument>
let rig: SecretRig
beforeEach(() => ((page = useFakeDocument()), (rig = secretRig(page.document))))
afterEach(() => page.restore())

test('it is masked and empty, and asks nothing of a password manager', () => {
  const { input, eye } = rig.add()
  assert.equal(input().type, 'password')
  assert.equal(input().value, '')
  assert.equal(input().autocomplete, 'new-password')
  for (const name of ['autocorrect', 'autocapitalize']) assert.equal(input().getAttribute(name), 'off', name)
  assert.equal(input().getAttribute('spellcheck'), 'false')
  assert.equal(input().placeholder, '')
  assert.deepEqual([eye.textContent, eye.getAttribute('aria-label'), off(eye)], ['Show', 'Show password', true])
})

test('a saved one reads Saved, and nothing of it is there until Show', () => {
  const { field, input, eye } = rig.add()
  field.open(true)
  assert.deepEqual([input().value, input().placeholder, off(eye)], ['', 'Saved', false])
  assert.deepEqual(field.state(), { has: false, bytes: 0, saved: true })
  assert.equal(rig.reads.length, 0)
})

test('Show reads the saved value and unmasks it; Hide takes it out again', async () => {
  const { field, input, eye } = rig.add()
  field.open(true)
  rig.press(eye)
  assert.deepEqual([eye.textContent, off(eye)], ['Showing…', true])
  await rig.answer(SAVED)
  assert.equal(input().value === SAVED, true)
  assert.deepEqual([input().type, eye.textContent, eye.getAttribute('aria-label')], ['text', 'Hide', 'Hide password'])
  // Unchanged, it is not something to save.
  assert.deepEqual(field.state(), { has: false, bytes: 0, saved: true })
  assert.equal(field.typed() === '', true)
  const shown = input()
  rig.press(eye)
  assert.equal(input() === shown, false, 'Undo has nothing to give back: the input is a new one')
  assert.deepEqual([shown.value, input().value, input().type, input().placeholder], ['', '', 'password', 'Saved'])
  assert.deepEqual(rig.said, ['Password shown', 'Password hidden'])
})

test('a typed value is only unmasked and masked', () => {
  const { input, eye } = rig.add()
  rig.type(input(), TYPED)
  const typed = input()
  rig.press(eye)
  assert.deepEqual([input().type, rig.reads.length], ['text', 0])
  rig.press(eye)
  assert.equal(input() === typed && input().value === TYPED, true)
  assert.equal(input().type, 'password')
})

test('a fetched value the person changes counts as typed from then', async () => {
  const { field, input, eye } = rig.add()
  field.open(true)
  rig.press(eye)
  await rig.answer(SAVED)
  rig.type(input(), `${SAVED}-more`)
  assert.equal(field.typed() === `${SAVED}-more`, true)
  rig.press(eye)
  assert.equal(input().value === `${SAVED}-more`, true)
  assert.equal(input().type, 'password')
})

test('emptying a typed field of a saved one goes back to Saved, masked', () => {
  const { field, input, eye } = rig.add()
  field.open(true)
  rig.type(input(), TYPED)
  rig.press(eye)
  rig.type(input(), '')
  assert.deepEqual([input().type, input().placeholder, eye.textContent], ['password', 'Saved', 'Show'])
  assert.deepEqual(field.state(), { has: false, bytes: 0, saved: true })
})

test('a value that cannot be read says so', async () => {
  for (const answer of [null, Promise.reject(new Error('no'))]) {
    const { field, input, eye, problem } = rig.add()
    field.open(true)
    rig.press(eye)
    await rig.answer(answer)
    assert.deepEqual([input().value, input().type, eye.textContent, problem()], ['', 'password', 'Show', "Couldn't read it. Try again."])
    assert.equal(rig.said.at(-1), "Couldn't read it. Try again.")
    field.dispose()
    page.document.body.replaceChildren()
  }
})

test('the form is told whether it holds something and how long that is in the stored text', () => {
  const { field, input } = rig.add()
  rig.type(input(), 'a"é')
  // Quotes around it, the quote escaped, and two bytes for é.
  assert.deepEqual(field.state(), { has: true, bytes: 7, saved: false })
  const totp = rig.add({ id: 'pk-totp', stored: withoutSpaces })
  rig.type(totp.input(), 'MADE UPSE CRET')
  assert.deepEqual(totp.field.state(), { has: true, bytes: 14, saved: false })
  assert.equal(totp.field.typed() === 'MADEUPSECRET', true)
})

test('a pasted text loses one line break at its end; with one inside nothing is pasted', () => {
  const { input, problem } = rig.add()
  assert.equal(rig.paste(input(), TYPED).defaultPrevented, false, 'one line is left to the browser')
  for (const ending of ['\n', '\r\n', '\r']) {
    input().value = ''
    assert.equal(rig.paste(input(), `${TYPED}${ending}`).defaultPrevented, true)
    assert.equal(input().value === TYPED, true)
  }
  for (const text of ['made-up\nsecond', 'made-up\n\n', '\nmade-up']) {
    assert.equal(rig.paste(input(), text).defaultPrevented, true)
    assert.equal(input().value === TYPED, true, 'nothing was pasted')
    assert.equal(problem(), 'Values can have only one line.')
  }
  assert.equal(rig.said.at(-1), 'Values can have only one line.')
  rig.type(input(), TYPED)
  assert.equal(problem(), '')
})

test('the authenticator secret can be taken away and brought back', () => {
  const { field, input, eye, other, element } = rig.add({ removable: true, what: () => 'authenticator secret' })
  field.open(false)
  assert.equal(seen(other), false, 'nothing saved to remove')
  field.open(true)
  assert.deepEqual([seen(other), other.textContent, other.getAttribute('aria-label')], [true, 'Remove', 'Remove authenticator secret'])
  rig.type(input(), TYPED)
  rig.press(other)
  assert.equal(element.all((node) => node.textContent === 'Will be removed when you save' && seen(node)).length, 1)
  assert.deepEqual([field.removed, input().readOnly, input().value, input().placeholder, off(eye)], [true, true, '', '', true])
  assert.deepEqual([other.textContent, page.document.activeElement === other], ['Undo', true])
  assert.deepEqual(field.state(), { has: false, bytes: 0, saved: false })
  rig.press(other)
  assert.deepEqual([field.removed, input().readOnly, input().placeholder, other.textContent], [false, false, 'Saved', 'Remove'])
})

test('a setting that loses Saved keeps what was typed and drops what was saved', async () => {
  const { field, input, eye } = rig.add()
  field.open(true)
  rig.press(eye)
  await rig.answer(SAVED)
  field.setSaved(false)
  assert.deepEqual([input().value, input().type, input().placeholder], ['', 'password', ''])
  field.setSaved(true)
  assert.deepEqual([input().value, input().placeholder], ['', 'Saved'], 'the fetched one does not come back')
  rig.press(eye)
  field.setSaved(false)
  await rig.answer(SAVED)
  assert.equal(input().value, '', 'an answer after the rename is thrown away')
  rig.type(input(), TYPED)
  field.setSaved(true)
  field.setSaved(false)
  assert.equal(input().value === TYPED, true)
})

test('while it is saved the field is read only and Show is off; without contact Show is off', () => {
  const { field, input, eye } = rig.add()
  rig.type(input(), TYPED)
  field.off(false, true)
  assert.deepEqual([input().readOnly, off(eye)], [true, true])
  field.off(true, false)
  assert.deepEqual([input().readOnly, off(eye)], [false, true])
  field.off(false, false)
  assert.deepEqual([input().readOnly, off(eye)], [false, false])
})

test('what the form finds wrong is under the field, and described by it', () => {
  const { field, input, problem } = rig.add({ hint: 'A made-up hint.' })
  assert.equal(input().getAttribute('aria-describedby'), 'pk-password-hint')
  field.wrong('Enter the password.')
  assert.equal(problem(), 'Enter the password.')
  assert.deepEqual([input().getAttribute('aria-describedby'), input().getAttribute('aria-invalid')], ['pk-password-error pk-password-hint', 'true'])
  field.wrong(undefined)
  assert.deepEqual([problem(), input().getAttribute('aria-invalid')], ['', null])
})
