import { assert, test } from 'orca/testing'
import type { MenuItem } from '../../view/elements/menu.ts'
import { arrange, NARROW } from './layout.ts'

const item = (id: string): MenuItem => ({ id, label: id, run() {} })
const clipboard = [item('send'), item('fetch')]
const sendKeys = [item('ctrl-w')]

test('the frame is narrow under 720 px', () => {
  assert.equal(NARROW, '(width < 720px)')
})

test('wide, each menu has its own items and More gets none of them', () => {
  assert.deepEqual(arrange(false, { clipboard, sendKeys }), { clipboard, sendKeys, lead: [] })
})

test('narrow, More takes the very same items, Clipboard before Send keys', () => {
  const narrow = arrange(true, { clipboard, sendKeys })
  assert.deepEqual([narrow.clipboard, narrow.sendKeys], [null, null])
  assert.deepEqual(narrow.lead, [...clipboard, ...sendKeys])
})

test('a menu with nothing in it has no button, and adds nothing to More', () => {
  assert.equal(arrange(false, { clipboard: [], sendKeys }).clipboard, null)
  assert.deepEqual(arrange(true, { clipboard: [], sendKeys }).lead, sendKeys)
})
