// Adding a computer asks for the page key: a key that changed costs the person nothing, and a
// refusal leaves the remote form's token nowhere. No assertion here prints the token or the key.

import { assert, test } from 'orca/testing'
import { done, errorText, fail } from '../../core/result.ts'
import { settle } from '../../testing/fake-clock.ts'
import { useFakeDocument } from '../../testing/fake-dom.ts'
import { holds, press, read } from '../../testing/fake-surface.ts'
import { PAGE_KEY } from '../../testing/page-host.ts'
import { panelPage } from '../../testing/panel-page.ts'
import { snapshot, space } from '../../testing/snapshots.ts'
import { written } from '../../testing/written.ts'

const TOKEN = 'made-up-remote-token'
const REFUSED = fail('not_from_page', errorText('not_from_page'))

type Fake = ReturnType<typeof useFakeDocument>

async function openForm(fake: Fake) {
  const page = await panelPage(fake.document, snapshot(1, { spaces: [space('app')] }))
  press(page.button('New computer'))
  page.field('pk-new-name').value = 'Box'
  const names = () => page.calls.map(([name]) => name)
  /** The sentences the form shows under its fields. */
  const said = () => read(page.part('pk-new'), 'pk-refused')
  return { page, names, said }
}

test('after the key changed, one press on Create makes one computer and the form shows one result', async () => {
  const fake = useFakeDocument()
  try {
    const { page, names, said } = await openForm(fake)
    press(page.button('Create'))
    await settle()
    await page.answer(REFUSED)
    assert.deepEqual(names(), ['space.create', 'space.create'])
    assert.deepEqual(page.keyed, names(), 'both with the key')
    assert.deepEqual(said(), [], 'nothing is said of the first')
    await page.answer(done({ spaceId: 'new' }))
    await page.clock.advance(5_000)
    assert.deepEqual(names(), ['space.create', 'space.create'], 'and no third')
    assert.ok(page.button('Create') === undefined, 'the form is closed')
  } finally {
    fake.restore()
  }
})

test('a refused remote computer leaves its token in no log, page text or error', async () => {
  const fake = useFakeDocument()
  try {
    const lines = await written(async () => {
      const { page, names, said } = await openForm(fake)
      page.field('pk-where-remote').dispatch('change')
      page.field('pk-new-address').value = 'https://box.example'
      const nowhere = () => assert.equal(holds(fake.document.body, TOKEN) || holds(fake.document.body, PAGE_KEY), false)
      // Refused twice, then a request that breaks with an error that quotes what was sent. Each answer is
      // made as it is used: a rejection left over by an early failure would be printed.
      const broken = () => Promise.reject(new Error(`could not send ${TOKEN} ${PAGE_KEY}`))
      for (const answers of [[() => REFUSED, () => REFUSED], [() => REFUSED, broken]]) {
        page.field('pk-new-token').value = TOKEN
        press(page.button('Create'))
        await settle()
        for (const answer of answers) await page.answer(answer())
        assert.equal(said().length, 1, 'one result')
        nowhere()
      }
      assert.deepEqual(names(), Array(4).fill('space.create'))
      assert.deepEqual(page.keyed, names(), 'each went with the key')
    })
    // A count, so that a failure prints neither.
    assert.equal(lines.length, 0)
  } finally {
    fake.restore()
  }
})
