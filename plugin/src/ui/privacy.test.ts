// Nothing the person types, and nothing on the Space's screen, may be written down (ui-plan section 9).

import { assert, test } from 'orca/testing'
import type { Failure, InputEvent, Result } from '../protocol.ts'
import { createLogs } from './panel/logs/logs.ts'
import { createNewComputer } from './panel/new-computer/new-computer.ts'
import { createInputQueue } from './core/input/input-queue.ts'
import { createKeys } from './core/input/keys.ts'
import { done, errorText, fail } from './core/result.ts'
import { fakeClock, settle } from './testing/fake-clock.ts'
import { useFakeDocument, type FakeElement } from './testing/fake-dom.ts'
import { buttons, fakeSurface, press, read } from './testing/fake-surface.ts'
import { frame } from './testing/frames.ts'
import { PAGE_KEY } from './testing/page-host.ts'
import { panelPage } from './testing/panel-page.ts'
import { project, snapshot, space } from './testing/snapshots.ts'
import { fakeWebCodecs } from './testing/webcodecs.ts'
import { written } from './testing/written.ts'
import { createPlayer, type PlayerDeps } from './view/screen/player.ts'
import type { Surface } from './view/surface/surface.ts'

const TYPED = 'Tr0ub4dor&3'
const TOKEN = 'sk-9f2c7e1a44b0'
const LOG_LINE = 'session cookie 5d41402abc4b'
test('typed text and screen content are never logged, stored or put in an error', async () => {
  const sent: InputEvent[][] = []
  const failures: Failure[] = []

  const lines = await written(async () => {
    const clock = fakeClock()
    const keys = createKeys('linux')
    let answer: () => Promise<Result> = async () => done(null)
    const queue = createInputQueue({
      send: (events) => {
        sent.push(events)
        return answer()
      },
      now: clock.now,
      setTimer: clock.setTimer,
      onError: (failure) => failures.push(failure)
    })
    const flags = { shiftKey: false, ctrlKey: false, altKey: false, metaKey: false }
    async function type(): Promise<void> {
      for (const [at, character] of [...TYPED].entries()) {
        const pressed = { key: character, code: `Digit${at}`, repeat: false, ...flags }
        for (const event of keys.down(pressed)) queue.push(event)
        for (const event of keys.up(pressed).events) queue.push(event)
      }
      await clock.advance(10_000)
    }

    await type()
    // Refused for the rate limit and sent again.
    answer = () => {
      answer = async () => done(null)
      return Promise.reject(Object.assign(new Error(`slow down: ${TYPED}`), { code: 'rate_limited' }))
    }
    await type()
    // A send that breaks, with an error that quotes what was sent.
    answer = () => Promise.reject(new Error(JSON.stringify(sent.at(-1))))
    await type()
    answer = async () => fail('stale_lease', 'Control moved.')
    await type()

    // The screen: its bytes go through the player, on to a decoder that fails.
    const web = fakeWebCodecs()
    const secret = btoa(`\0\0\0\x01\x67\x42\xc0\x28${TYPED}`)
    const player = createPlayer({
      canvas: web.canvas,
      VideoDecoder: web.FakeDecoder as unknown as PlayerDeps['VideoDecoder'],
      EncodedVideoChunk: web.EncodedVideoChunk as unknown as PlayerDeps['EncodedVideoChunk'],
      createImageBitmap: () => Promise.reject(new Error(`unreadable: ${TYPED}`)),
      requestAnimationFrame: web.requestAnimationFrame,
      now: clock.now,
      onNeedKey() {},
      onJpegOnly() {},
      onDecoded() {},
      onPainted() {}
    })
    for (let seq = 1; seq <= 4; seq++) {
      player.push(frame(seq, { key: true, data: secret, epoch: seq }))
      web.decoders.at(-1)?.fail()
    }
    player.push(frame(5, { codec: 'jpeg', key: true, data: secret }))
    await settle()
    player.stop()
  })

  const typed = (events: InputEvent[]) => events.map((e) => (e.kind === 'key' && e.down ? e.key : '')).join('')
  assert.ok(typed(sent.flat()).startsWith(TYPED), 'the text did go through')
  assert.deepEqual(lines, [])
  assert.equal(failures.length, 1)
  assert.ok(!JSON.stringify(failures).includes('"key"') && !JSON.stringify(failures).includes(TYPED))
})

/** True when any element under this one, or this one, still holds the text anywhere. */
function holds(node: FakeElement, text: string): boolean {
  const own = Object.entries(node)
    .filter(([key]) => key !== 'parent' && key !== 'ownerDocument' && key !== 'children')
    .flatMap(([, value]) => (value instanceof Map ? [...value.values()] : value && typeof value === 'object' ? Object.values(value) : [value]))
  return own.some((value) => typeof value === 'string' && value.includes(text)) || node.children.some((child) => holds(child, text))
}

test('a token typed and submitted is afterwards in no field, console line or storage, refused or not', async () => {
  const fake = useFakeDocument()
  try {
    const host = fakeSurface(fake.document)
    const lines = await written(async () => {
      const made = createNewComputer(host.surface, { onStarted() {}, onRefused: () => false, say() {}, unsay() {} })
      const element = made.element as unknown as FakeElement
      fake.document.body.append(element)
      made.update()
      const find = (id: string) => element.all((node) => node.id === id)[0]!
      const button = (label: string) => buttons(element, label)[0]!
      // Each made only when it is used, or a test that fails early leaves a rejection with no handler.
      const answers = [
        () => fail('invalid_input', 'That address did not answer.'),
        // A request that breaks, with an error that quotes what was sent.
        () => Promise.reject(new Error(`could not send ${TOKEN}`)),
        () => done({ spaceId: 's1' })
      ]
      press(button('New computer'))
      find('pk-where-remote').dispatch('change')
      find('pk-new-name').value = 'Box'
      find('pk-new-address').value = 'https://box.example'
      for (const answer of answers) {
        find('pk-new-token').value = TOKEN
        press(button('Create'))
        assert.equal(holds(fake.document.body, TOKEN), false, 'gone as it is sent')
        await host.answer(answer())
        assert.equal(holds(fake.document.body, TOKEN), false)
      }
      // Cancelling a form with a token typed leaves none either.
      press(button('New computer'))
      find('pk-where-remote').dispatch('change')
      find('pk-new-token').value = TOKEN
      assert.equal(holds(fake.document.body, TOKEN), true, 'the search finds one that is there')
      press(button('Cancel'))
      assert.equal(holds(fake.document.body, TOKEN), false)
    })
    assert.equal(host.calls.filter(([, input]) => input.source.token === TOKEN).length, 3, 'it did go')
    assert.deepEqual(lines, [])
  } finally {
    fake.restore()
  }
})

test('the page key is in no element, console line, storage or error, refused or not', async () => {
  const fake = useFakeDocument()
  try {
    const refused = fail('not_from_page', errorText('not_from_page'))
    const lines = await written(async () => {
      const page = await panelPage(fake.document, snapshot(1, { spaces: [space('app')] }))
      const nowhere = () => assert.equal(holds(fake.document.body, PAGE_KEY), false)
      // Refused, sent once more and refused again, so the page says so.
      press(page.button('Take Control'))
      await settle()
      await page.answer(refused)
      await page.answer(refused)
      assert.equal(holds(fake.document.body, errorText('not_from_page')), true)
      nowhere()
      // A request that breaks, with an error that quotes what was sent.
      press(page.button('Take Control'))
      await settle()
      await page.answer(Promise.reject(new Error(`could not send ${PAGE_KEY}`)))
      nowhere()
      assert.deepEqual(page.keyed, ['lease.take', 'lease.take', 'lease.take'], 'it did go')
    })
    // A count, so that a failure prints no key.
    assert.equal(lines.length, 0)
  } finally {
    fake.restore()
  }
})

for (const source of ['logs', 'output'] as const) {
  test(`${source} lines are in no element, console line or storage once the view is closed`, async () => {
    const fake = useFakeDocument()
    try {
      const host = fakeSurface(fake.document)
      host.store.snapshot = { ...host.store.snapshot!, spaces: [space('app')] }
      const saved: string[] = []
      const surface = Object.assign(host.surface as object, {
        saveFile: ({ data }: { data: string }) => (saved.push(data), Promise.reject(new Error(`no: ${data}`)))
      }) as unknown as Surface
      const lines = await written(async () => {
        const logs = createLogs(surface, { say: (text) => assert.ok(!text.includes(LOG_LINE)), onToggle() {}, onClosed() {} })
        const element = logs.element as unknown as FakeElement
        fake.document.body.append(element)
        logs.open('app', source)
        await host.answer(done({ lines: [LOG_LINE], truncated: true }))
        assert.equal(holds(fake.document.body, LOG_LINE), true)
        press(buttons(element, 'Save…')[0]!)
        await settle()
        press(buttons(element, 'Refresh')[0]!)
        press(buttons(element, 'Close')[0]!)
        assert.equal(holds(fake.document.body, LOG_LINE), false)
        // What was still on its way comes in after the view has gone.
        await host.answer(done({ lines: [LOG_LINE], truncated: false }))
        assert.equal(holds(fake.document.body, LOG_LINE), false)
      })
      assert.equal(saved.length, 1)
      assert.deepEqual(lines, [])
    } finally {
      fake.restore()
    }
  })
}

test("what the agent typed, were it in a post of its actions, reaches no element, console line or storage", async () => {
  const fake = useFakeDocument()
  try {
    const page = await panelPage(fake.document, snapshot(1, { spaces: [space('app')] }))
    await page.post('viewer.frame', frame(1, { codec: 'jpeg', key: true }))
    // Fields the contract does not have, and the text where a number or a kind belongs.
    const extra = { text: TYPED, key: TYPED, code: TYPED }
    const action = (seq: number, over: object) => ({ seq, at: 1000 + seq * 100, x: 0.5, y: 0.5, ...extra, ...over })
    const actions = [
      action(1, { kind: 'type' }),
      action(2, { kind: TYPED }),
      action(3, { kind: 'drag', toX: TYPED, toY: TYPED }),
      action(4, { kind: 'click', x: TYPED, y: TYPED }),
      action(5, { kind: 'key' })
    ]
    const said: string[] = []
    const lines = await written(async () => {
      await page.post('viewer.agent', { viewerId: 'v1', actions, ...extra })
      for (let i = 0; i < 8; i++) {
        said.push(...read(page.body, 'pk-agent-pill'))
        assert.equal(holds(fake.document.body, TYPED), false)
        await page.clock.advance(100)
      }
    })
    assert.ok(said.includes('Typing') && said.includes('Key'), 'the post was played')
    assert.deepEqual(lines, [])
  } finally {
    fake.restore()
  }
})

test('a failure’s details are on show, and reach no console line, storage or error', async () => {
  const fake = useFakeDocument()
  const failure = { code: 'setup_failed' as const, message: 'Broke.', details: [TYPED], output: false }
  const lines = await written(async () => {
    await panelPage(fake.document, snapshot(1, { spaces: [space('app', { project: project({ failure }) })] }))
    assert.equal(holds(fake.document.body, TYPED), true)
  }).finally(fake.restore)
  assert.deepEqual(lines, [])
})
