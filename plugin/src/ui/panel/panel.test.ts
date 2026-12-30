// How the panel joins its parts, on the whole panel: a computer the person picks while another is
// being made stays on show.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import type { Orphan, Space } from '../../protocol.ts'
import { done } from '../core/result.ts'
import { useFakeDocument } from '../testing/fake-dom.ts'
import { press } from '../testing/fake-surface.ts'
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
