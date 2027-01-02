import { afterEach, assert, beforeEach, test } from 'orca/testing'
import { useFakeDocument } from '../../testing/fake-dom.ts'
import { createAnnouncer } from './announcer.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

test('unsay empties the region only while it still holds that text', () => {
  const news = createAnnouncer()
  news.say('Connecting…')
  news.say('1 thing needs fixing')
  news.unsay('Connecting…')
  assert.equal(news.element.textContent, '1 thing needs fixing')
  news.unsay('1 thing needs fixing')
  assert.equal(news.element.textContent, '')
})
