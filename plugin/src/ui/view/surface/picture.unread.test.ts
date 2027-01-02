// Frames that arrive and never become a picture end in Try again, whatever keeps them from being
// read. "Read" is decoded: a page that never paints must not fail for that.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import type { Frame } from '../../../protocol.ts'
import { settle } from '../../testing/fake-clock.ts'
import { useFakeDocument } from '../../testing/fake-dom.ts'
import { buttons, press, read } from '../../testing/fake-surface.ts'
import type { Browser } from '../../testing/page-host.ts'
import { panelPage } from '../../testing/panel-page.ts'
import { jpeg, key } from '../../testing/player-rig.ts'
import { snapshot, space } from '../../testing/snapshots.ts'
import { fakeWebCodecs } from '../../testing/webcodecs.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

const unreadable = () => Promise.reject(new Error('not a picture'))
const readable = () => Promise.resolve({ width: 640, height: 400, close() {} })

/** A panel with one running computer, whose worker sends a frame every 2 s. */
async function watching(browser: Browser, next: (seq: number) => Frame) {
  const page = await panelPage(fake.document, snapshot(1, { spaces: [space('app')] }), browser)
  let seq = 0
  return {
    ...page,
    async frames(ms: number) {
      for (let passed = 0; passed < ms; passed += 2000) {
        await page.post('viewer.frame', next(++seq))
        await page.clock.advance(2000)
      }
    },
    /** What lies over the picture, or nothing when it shows. */
    says: () => read(page.body, 'pk-overlay-text').join(),
    tryAgain: () => buttons(page.body, 'Try again')
  }
}

const CAUSES: Record<string, () => [Browser, (seq: number) => Frame]> = {
  'stills that cannot be read': () => [{ view: { createImageBitmap: unreadable } }, jpeg],
  'H.264 with no picture and no error': () => {
    const web = fakeWebCodecs() // its decoders hand out nothing unless told to
    return [{ view: { VideoDecoder: web.FakeDecoder, EncodedVideoChunk: web.EncodedVideoChunk } }, key]
  },
  'a canvas with no 2D context': () => [{ context: () => null }, jpeg]
}

for (const [cause, make] of Object.entries(CAUSES)) {
  test(`${cause}: 10 s reopens at once, 10 s more stays with Try again, which starts afresh`, async () => {
    const page = await watching(...make())
    for (const round of ['first', 'after Try again']) {
      await page.frames(12_000)
      assert.equal(page.says(), 'The picture has stopped. Reconnecting…', round)
      await page.frames(12_000)
      assert.equal(page.says(), "Can't show the desktop right now.", round)
      press(page.tryAgain()[0]!)
      await settle() // until the new viewer is open
      assert.deepEqual([page.says(), page.tryAgain().length], ['Connecting to the desktop…', 0], round)
    }
  })
}

test('one unreadable still among good ones changes nothing', async () => {
  let stills = 0
  const page = await watching({ view: { createImageBitmap: () => (++stills === 3 ? unreadable() : readable()) } }, jpeg)
  await page.frames(60_000)
  assert.deepEqual([page.says(), page.tryAgain().length], ['', 0])
})
