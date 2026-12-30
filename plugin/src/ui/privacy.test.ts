// Nothing the person types, and nothing on the Space's screen, may be written down (ui-plan section 9).

import { assert, test } from 'orca/testing'
import type { Failure, InputEvent, Result } from '../protocol.ts'
import { createInputQueue } from './core/input/input-queue.ts'
import { createKeys } from './core/input/keys.ts'
import { done, fail } from './core/result.ts'
import { fakeClock, settle } from './testing/fake-clock.ts'
import { frame } from './testing/frames.ts'
import { fakeWebCodecs } from './testing/webcodecs.ts'
import { createPlayer, type PlayerDeps } from './view/screen/player.ts'

const TYPED = 'Tr0ub4dor&3'
const METHODS = ['log', 'info', 'warn', 'error', 'debug', 'trace', 'dir', 'table'] as const

/** Runs `run` and returns every line written to the console or to web storage meanwhile. */
async function written(run: () => Promise<void>): Promise<string[]> {
  const lines: string[] = []
  const note = (...parts: unknown[]) =>
    void lines.push(parts.map((p) => (p instanceof Error ? String(p.stack) : (JSON.stringify(p) ?? String(p)))).join(' '))
  const console_ = METHODS.map((name) => [name, console[name]] as const)
  const storages = ['localStorage', 'sessionStorage'].map(
    (name) => [name, Object.getOwnPropertyDescriptor(globalThis, name)] as const
  )
  for (const name of METHODS) console[name] = note
  for (const [name] of storages) {
    Object.defineProperty(globalThis, name, {
      configurable: true,
      value: { setItem: note, getItem: () => null, removeItem() {} }
    })
  }
  try {
    await run()
  } finally {
    for (const [name, method] of console_) console[name] = method
    for (const [name, before] of storages) {
      if (before) Object.defineProperty(globalThis, name, before)
      else Reflect.deleteProperty(globalThis, name)
    }
  }
  return lines
}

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
      onJpegOnly() {}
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
