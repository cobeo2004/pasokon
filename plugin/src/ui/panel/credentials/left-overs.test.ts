// Credentials of a removed workspace: kept, or deleted after a question.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import { done, fail } from '../../core/result.ts'
import { credentialsPage, vault, type CredentialsPage } from '../../testing/credentials-page.ts'
import { useFakeDocument } from '../../testing/fake-dom.ts'
import { off, press, seen, withClass } from '../../testing/fake-surface.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

const docs = (count = 2) => ({ workspaceId: 'ws-docs', workspaceName: 'docs', count })
const web = { workspaceId: 'ws-web', workspaceName: 'web', count: 1 }

async function open(...leftOver: ReturnType<typeof docs>[]) {
  const on = await credentialsPage(fake.document, { vault: vault({ leftOver }) })
  await on.open()
  return on
}
const lines = (on: CredentialsPage) => withClass(on.body, 'pk-left-over-text').map((node) => node.textContent)
const question = (on: CredentialsPage) =>
  on.view().all((node) => node.getAttribute('role') === 'alertdialog' && seen(node))[0]
const heading = (on: CredentialsPage) => on.view().all((node) => node.id === 'pk-credentials-title')[0]!

test('the button says that a question waits, and how many', async () => {
  const on = await credentialsPage(fake.document)
  const button = async (...leftOver: ReturnType<typeof docs>[]) => {
    await on.next({ vault: vault({ leftOver }) })
    return on.opener().textContent
  }
  assert.equal(await button(), 'Credentials')
  assert.equal(await button(docs()), 'Credentials, 1 question')
  assert.equal(await button(docs(), web), 'Credentials, 2 questions')
})

test('each removed workspace has its line, above the grants and the groups', async () => {
  const on = await open(docs(), web)
  assert.deepEqual(lines(on), [
    'The workspace docs is gone. Its 2 credentials are still saved.',
    'The workspace web is gone. Its 1 credential is still saved.'
  ])
  const order = on.part('pk-credentials-list').children.map((node) => node.className.split(' ')[0])
  assert.deepEqual(order.slice(0, 2), ['pk-left-overs', 'pk-grants'])
})

test('Keep asks for nothing more, and the line goes', async () => {
  const on = await open(docs())
  press(on.button('Keep', on.view()))
  await on.clock.advance(0)
  assert.deepEqual(on.sent('credential.leftOver'), [{ workspaceId: 'ws-docs', op: 'keep' }])
  assert.equal(on.keyed.includes('credential.leftOver'), true)
  await on.answer(done(null))
  assert.deepEqual(lines(on), [])
  assert.equal(on.focused() === heading(on), true)
})

test('and it does not come back while the Snapshot still lists it, nor in the button', async () => {
  const on = await open(docs())
  press(on.button('Keep', on.view()))
  await on.answer(done(null))
  await on.next({ vault: vault({ leftOver: [docs()] }) })
  assert.deepEqual(lines(on), [])
  press(on.button('Close', on.view()))
  assert.equal(on.opener().textContent, 'Credentials')
})

test('Delete asks in place first, with Cancel taking the focus', async () => {
  const on = await open(docs())
  press(on.button('Delete…', on.view()))
  assert.equal(question(on)!.textContent.includes("Delete 2 credentials of docs? This can't be undone."), true)
  assert.equal(on.focused().textContent, 'Cancel')
  assert.deepEqual(on.sent('credential.leftOver'), [])
  press(on.button('Delete', question(on)!))
  await on.clock.advance(0)
  assert.deepEqual(on.sent('credential.leftOver'), [{ workspaceId: 'ws-docs', op: 'delete' }])
  assert.equal(off(on.button('Keep', on.view())), true)
  await on.answer(done(null))
  assert.deepEqual(lines(on), [])
})

test('one credential is asked about as one', async () => {
  const on = await open(web)
  press(on.button('Delete…', on.view()))
  assert.equal(question(on)!.textContent.includes("Delete 1 credential of web? This can't be undone."), true)
})

test('a question whose count changes is withdrawn, and deletes nothing', async () => {
  const on = await open(docs(2))
  press(on.button('Delete…', on.view()))
  await on.next({ vault: vault({ leftOver: [docs(3)] }) })
  assert.equal(question(on), undefined)
  assert.deepEqual(on.sent('credential.leftOver'), [])
  assert.equal(on.focused() === heading(on), true)
})

test('so is one asked before contact was lost', async () => {
  const on = await open(docs())
  press(on.button('Delete…', on.view()))
  on.offline(true)
  await on.clock.advance(12_000)
  assert.equal(question(on), undefined)
  assert.equal(off(on.button('Keep', on.view())), true)
})

test('and one whose workspace is no longer listed', async () => {
  const on = await open(docs())
  press(on.button('Delete…', on.view()))
  await on.next({ vault: vault({ leftOver: [] }) })
  assert.equal(question(on), undefined)
})

test('a refused Keep says why and leaves the line', async () => {
  const on = await open(docs())
  press(on.button('Keep', on.view()))
  await on.answer(fail('backend_failed', 'The desktop did not answer.'))
  assert.equal(withClass(on.body, 'pk-left-over-error')[0]!.textContent, 'The desktop did not answer.')
  assert.equal(on.said(), 'The desktop did not answer.')
  assert.equal(off(on.button('Keep', on.view())), false)
  press(on.button('Keep', on.view()))
  await on.answer(Promise.reject(new Error('made-up timeout')))
  assert.equal(on.said(), "pasokon didn't answer. Try again.")
})
