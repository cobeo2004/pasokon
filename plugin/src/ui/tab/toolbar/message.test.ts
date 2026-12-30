import { afterEach, assert, beforeEach, test } from 'orca/testing'
import { fakeClock } from '../../testing/fake-clock.ts'
import { useFakeDocument, type FakeElement } from '../../testing/fake-dom.ts'
import { createMessage } from './message.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

function setUp() {
  const clock = fakeClock()
  const message = createMessage(clock.setTimer)
  return { clock, message, element: message.element as unknown as FakeElement }
}

test('a result shows for 4 s in a polite live region that is always in the page', async () => {
  const { clock, message, element } = setUp()
  assert.equal(element.getAttribute('aria-live'), 'polite')
  assert.equal(element.hidden, false)
  message.say('app', { text: 'Sent', failed: false })
  assert.equal(element.textContent, 'Sent')
  await clock.advance(3999)
  assert.equal(element.textContent, 'Sent')
  await clock.advance(1)
  assert.equal(element.textContent, '')
  assert.equal(element.hidden, false, 'or the next one would not be announced')
})

test('the next result has its own 4 s', async () => {
  const { clock, message, element } = setUp()
  message.say('app', { text: 'Sent', failed: false })
  await clock.advance(3000)
  message.say('app', { text: 'Copied', failed: false })
  await clock.advance(3999)
  assert.equal(element.textContent, 'Copied')
  await clock.advance(1)
  assert.equal(element.textContent, '')
})

test('a failure is marked as one, and the next result is not', () => {
  const { message, element } = setUp()
  message.say('app', { text: "That's over 1 MB", failed: true })
  assert.ok(element.className.split(' ').includes('pk-error'))
  message.say('app', { text: 'Sent', failed: false })
  assert.ok(!element.className.split(' ').includes('pk-error'))
})

test('what was said of one computer is not shown over another, and it can be cleared', () => {
  const { message, element } = setUp()
  message.say('app', { text: 'Sent', failed: false })
  message.about('app')
  assert.equal(element.textContent, 'Sent')
  message.about('docs')
  assert.equal(element.textContent, '')
  message.say('docs', { text: 'Copied', failed: false })
  message.about(null)
  assert.equal(element.textContent, '')
  message.say('docs', { text: 'Copied', failed: false })
  message.clear()
  assert.equal(element.textContent, '')
})
