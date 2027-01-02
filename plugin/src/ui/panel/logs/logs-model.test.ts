import { assert, test } from 'orca/testing'
import { fileName, logsModel } from './logs-model.ts'

type Input = Parameters<typeof logsModel>[0]
const model = (over: Partial<Input> = {}) =>
  logsModel({ name: 'app', lines: ['one', 'two'], truncated: false, refused: null, saved: null, lost: false, ...over })

test('the lines, one under another, under the computer’s name', () => {
  assert.deepEqual(model(), {
    title: 'Logs for app',
    text: 'one\ntwo',
    note: null,
    empty: null,
    refused: null,
    status: null,
    refresh: { disabled: false },
    save: { disabled: false },
    close: { disabled: false }
  })
})

test('cut lines, none, and not yet asked are each said', () => {
  assert.equal(model({ truncated: true }).note, 'Only the last lines are shown.')
  assert.equal(model({ lines: [] }).empty, 'No logs yet.')
  assert.equal(model({ lines: null }).empty, 'Loading…')
  assert.equal(model({ lines: null, refused: 'No.' }).empty, null)
  assert.equal(model({ lines: [] }).save.disabled, true)
  assert.equal(model({ lines: null }).save.disabled, true)
})

test('how saving went, in words', () => {
  assert.equal(model({ saved: 'saved' }).status, 'Saved')
  assert.equal(model({ saved: 'failed' }).status, "Couldn't save the logs.")
})

test('without contact every button is off', () => {
  const { refresh, save, close } = model({ lost: true })
  assert.deepEqual([refresh.disabled, save.disabled, close.disabled], [true, true, true])
})

test('the file is named for the computer, keeping letters, digits, space, dot, dash and underscore', () => {
  assert.equal(fileName('app'), 'app-logs.txt')
  assert.equal(fileName('My app_2.0-b'), 'My app_2.0-b-logs.txt')
  assert.equal(fileName('a/b\\c:d*e?f"g<h>i|j'), 'a-b-c-d-e-f-g-h-i-j-logs.txt')
  assert.equal(fileName('../../etc'), '..-..-etc-logs.txt')
  assert.equal(fileName('tab\there\nnew\u0000nul'), 'tab-here-new-nul-logs.txt')
  assert.equal(fileName('café — naïve'), 'café - naïve-logs.txt')
  assert.equal(fileName('cafe\u0301'), 'café-logs.txt')
  assert.equal(fileName('日本語 ١٢'), '日本語 ١٢-logs.txt')
  assert.equal(fileName('x\u202egnp.exe'), 'x-gnp.exe-logs.txt')
  assert.equal(fileName('🚀'), '--logs.txt')
})

test('lines that are all blank are no logs: none are shown, and there is nothing to save', () => {
  for (const lines of [[''], ['', ''], ['  ', '\t', '']]) {
    const it = model({ lines })
    assert.deepEqual([it.text, it.empty, it.save.disabled], ['', 'No logs yet.', true])
  }
})

test('blank lines among others are shown as they are', () => {
  const it = model({ lines: ['', 'one', ' ', 'two', ''] })
  assert.deepEqual([it.text, it.empty, it.save.disabled], ['\none\n \ntwo\n', null, false])
})

test('a cut log of only blank lines says there are none, without saying it was cut', () => {
  for (const lines of [[], [''], ['  ', '']]) {
    const it = model({ lines, truncated: true })
    assert.deepEqual([it.note, it.empty], [null, 'No logs yet.'])
  }
  assert.equal(model({ lines: ['', 'one'], truncated: true }).note, 'Only the last lines are shown.')
})

test('the project’s output has its own title, words and file', () => {
  assert.equal(model({ source: 'output' }).title, 'Output on app')
  assert.equal(model({ source: 'output', lines: [] }).empty, 'No output yet.')
  assert.equal(model({ source: 'output', saved: 'failed' }).status, "Couldn't save the output.")
  assert.equal(model({ source: 'output', saved: 'saved' }).status, 'Saved')
  assert.equal(fileName('my/app', 'output'), 'my-app-output.txt')
})
