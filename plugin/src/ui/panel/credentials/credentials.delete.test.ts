// Delete: asked in its row, off while it is on its way, and what each answer does.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import { credentialsPage, listOf, refusal, vault, type CredentialsPage } from '../../testing/credentials-page.ts'
import { credential, keyCredential } from '../../testing/credentials.ts'
import { useFakeDocument } from '../../testing/fake-dom.ts'
import { off, press } from '../../testing/fake-surface.ts'

let page: ReturnType<typeof useFakeDocument>
beforeEach(() => (page = useFakeDocument()))
afterEach(() => page.restore())

const DELETE = 'Delete Staging login…'

async function asked(): Promise<CredentialsPage> {
  const on = await credentialsPage(page.document)
  await on.open(credential(), keyCredential())
  press(on.named(DELETE)!)
  return on
}
/** The button of the question, not a row's. */
const yes = (on: CredentialsPage) => on.button('Delete', on.part('pk-confirm'))

test('it asks in its row, and Cancel gives the focus back', async () => {
  const on = await asked()
  const question = on.part('pk-confirm')
  assert.equal(question.parent === on.named(DELETE)!.parent!.parent, true)
  assert.equal(question.textContent.includes("Delete Staging login? Agents can't use it any more."), true)
  press(on.button('Cancel', question))
  assert.deepEqual([on.part('pk-confirm'), on.sent('credential.delete')], [undefined, []])
  assert.equal(on.focused() === on.named(DELETE), true)
})

test('while it is on its way the row’s buttons are off; done, the row goes and it is said', async () => {
  const on = await asked()
  press(yes(on))
  assert.deepEqual(on.sent('credential.delete'), [{ id: 'c1' }])
  assert.deepEqual([off(on.named(DELETE)!), off(on.named('Edit Staging login')!), off(on.named('Edit Payments key')!)], [true, true, false])
  press(on.named(DELETE)!)
  assert.equal(on.part('pk-confirm'), undefined)
  await on.answer({ ok: true, value: null })
  assert.deepEqual([on.rowNames(), on.said(), on.focused().textContent], [['Payments key'], 'Staging login deleted', 'Credentials'])
  assert.equal(on.sent('credential.list').length, 2)
})

test('a refused delete says why in the row, and asks for nothing', async () => {
  const on = await asked()
  press(yes(on))
  await on.answer(refusal('Made-up refusal.'))
  assert.deepEqual([on.part('pk-refused').textContent, on.said()], ['Made-up refusal.', 'Made-up refusal.'])
  assert.deepEqual([off(on.named(DELETE)!), on.sent('credential.list').length], [false, 1])
})

test('an unanswered delete says so in the row and asks for the list again', async () => {
  const on = await asked()
  press(yes(on))
  await on.answer(Promise.reject(new Error('gone')))
  assert.equal(on.part('pk-refused').textContent, "pasokon didn't answer. Try again.")
  assert.equal(on.sent('credential.list').length, 2)
})

test('the question is withdrawn when its row goes, and the heading has the focus', async () => {
  const on = await asked()
  await on.next({ vault: vault({ rev: 2 }) })
  await on.answer(listOf(keyCredential()))
  assert.deepEqual([on.part('pk-confirm'), on.focused().textContent, on.sent('credential.delete')], [undefined, 'Credentials', []])
})

test('the question is withdrawn when contact is lost, or when the form opens', async () => {
  const on = await asked()
  press(on.named('Edit Payments key')!)
  assert.equal(on.part('pk-confirm'), undefined)
  press(on.button('Cancel', on.view()))
  press(on.named(DELETE)!)
  on.offline(true)
  await on.clock.advance(5_000)
  assert.equal(on.part('pk-confirm'), undefined)
})

test('a delete answered late leaves the focus where the person went', async () => {
  const on = await asked()
  press(yes(on))
  press(on.named('Delete Payments key…')!)
  const at = on.focused()
  await on.answer({ ok: true, value: null })
  assert.deepEqual([on.rowNames(), on.focused() === at, at.textContent], [['Payments key'], true, 'Cancel'])
})
