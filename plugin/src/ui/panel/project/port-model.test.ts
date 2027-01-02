// The port's check of what was typed, its sentences and its one button.

import { assert, test } from 'orca/testing'
import type { Project } from '../../../protocol.ts'
import { project, remoteSpace, space } from '../../testing/snapshots.ts'
import { portHint, portModel, portOf } from './port-model.ts'

const TYPED: [string, number | null][] = [
  ['1023', null],
  ['1024', 1024],
  ['49151', 49151],
  ['49152', null],
  [' 5173 ', 5173],
  ['5173.5', null],
  ['abc', null],
  ['', null],
  ['-5173', null],
  ['0x1435', null],
  ['5e3', null]
]
for (const [text, port] of TYPED) {
  test(`“${text}” in the field is ${port ?? 'no port'}`, () => assert.equal(portOf(text), port))
}

test('the sentence under the field names the port once there is a right one', () => {
  assert.equal(portHint(' 5173'), 'Lets this computer open localhost:5173 on your Mac. Nothing else on your Mac.')
  for (const text of ['', '80', 'abc']) {
    assert.equal(portHint(text), 'Lets this computer open one port on your Mac. Nothing else on your Mac.')
  }
})

function model(over: Partial<Project> = {}, { lost = false, ready = true, pending = null as 'allow' | 'stop' | null } = {}) {
  return portModel({ space: space('bot', { project: project(over) }), lost, ready, pending })!
}

test('only a Docker computer with a known project has one', () => {
  assert.equal(portModel({ space: remoteSpace('far', { project: project() }), lost: false, ready: true, pending: null }), null)
  assert.equal(portModel({ space: space('mac', { backend: 'lume', project: project() }), lost: false, ready: true, pending: null }), null)
  assert.equal(portModel({ space: space('bot'), lost: false, ready: true, pending: null }), null)
})

test('off it offers Allow, on it says which port and offers Stop allowing', () => {
  assert.deepEqual([model().on, model().label, model().off], [null, 'Allow', false])
  const on = model({ port: 5173 })
  assert.deepEqual([on.on, on.label, on.off], ['This computer can open localhost:5173 on your Mac.', 'Stop allowing', false])
})

test('the field starts with the port the manifest previews', () => {
  assert.equal(model({ manifest: { kind: 'ok', previewPort: 3000, start: true } }).preview, '3000')
  assert.equal(model({ manifest: { kind: 'ok', previewPort: null, start: true } }).preview, '')
  assert.equal(model({ manifest: { kind: 'none' } }).preview, '')
  assert.equal(model().preview, '')
})

test('a press waits with its own word, and lost contact or pasokon not ready turns it off', () => {
  assert.deepEqual([model({}, { pending: 'allow' }).label, model({}, { pending: 'allow' }).off], ['Allowing…', true])
  assert.deepEqual([model({ port: 1 }, { pending: 'stop' }).label, model({ port: 1 }, { pending: 'stop' }).off], ['Stopping…', true])
  assert.equal(model({}, { lost: true }).off, true)
  assert.equal(model({}, { ready: false }).off, true)
})
