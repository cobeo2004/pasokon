import { assert, test } from 'orca/testing'
import { LOST } from '../view/words.ts'
import { nothingText, spaceIn } from './space-file.ts'

const file = (content: unknown) => JSON.stringify(content)
const APP = file({ version: 1, spaceId: 'app' })

test('a good file names its Space', () => {
  assert.equal(spaceIn(APP), 'app')
  assert.equal(spaceIn(file({ version: 1, spaceId: `a${'-'.repeat(63)}` })), `a${'-'.repeat(63)}`)
})

test('anything else names none', () => {
  const bad = {
    'a wrong version': file({ version: 2, spaceId: 'app' }),
    'a version as text': file({ version: '1', spaceId: 'app' }),
    'no id': file({ version: 1 }),
    'an id that is not text': file({ version: 1, spaceId: 7 }),
    'an id with a path': file({ version: 1, spaceId: '../app' }),
    'an id with capitals': file({ version: 1, spaceId: 'App' }),
    'an id that starts with a dash': file({ version: 1, spaceId: '-app' }),
    'an id that is too long': file({ version: 1, spaceId: 'a'.repeat(65) }),
    'not JSON': '{"version":1,',
    'JSON that is null': 'null',
    'JSON that is a number': '1',
    empty: ''
  }
  for (const [what, text] of Object.entries(bad)) assert.equal(spaceIn(text), null, what)
  assert.equal(spaceIn(undefined), null)
  assert.equal(spaceIn(null), null)
})

const say = (text: string | null | undefined, over: { known?: boolean; lost?: boolean } = {}) =>
  nothingText({ file: text, known: true, lost: false, ...over })

test('with no Space to show, the tab says why', () => {
  assert.equal(say(undefined), 'Loading…', 'the file is not in yet')
  assert.equal(say(APP, { known: false }), 'Loading…', 'nothing is known of the computers yet')
  assert.equal(say(APP), 'This computer no longer exists.')
  for (const text of ['nonsense', '', null]) {
    assert.equal(say(text), "This file doesn't point to a computer.", String(text))
    assert.equal(say(text, { known: false }), "This file doesn't point to a computer.", 'no Snapshot is needed to tell')
  }
})

test('while contact is lost it does not say what it cannot know', () => {
  assert.equal(say(APP, { lost: true }), LOST)
  assert.equal(say(APP, { lost: true, known: false }), LOST)
  assert.equal(say(undefined, { lost: true, known: false }), LOST)
  assert.equal(say('nonsense', { lost: true }), "This file doesn't point to a computer.")
})
