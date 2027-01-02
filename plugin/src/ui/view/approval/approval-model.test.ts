import { assert, test } from 'orca/testing'
import type { Approval } from '../../../protocol.ts'
import { approval, space } from '../../testing/snapshots.ts'
import { waitsUntil } from '../words.ts'
import { approvalCard } from './approval-model.ts'

type With = Partial<Parameters<typeof approvalCard>[1]>

const card = (asked: Approval = approval(), over: With = {}) =>
  approvalCard(asked, {
    spaces: [space('app', { name: 'Build box' })],
    total: 1,
    lost: false,
    pending: null,
    whole: null,
    locale: 'en-GB',
    ...over
  })!

const offs = (made = card()) => made.buttons.map((button) => button.off)
const texts = (made = card()) => made.buttons.map((button) => button.text)
const command = (text: string) => approval({ target: { kind: 'command', text } })

test('with nothing to ask there is no card', () => {
  assert.equal(approvalCard(null, { spaces: [], total: 0, lost: false, pending: null, whole: null, locale: 'en' }), null)
})

test('a card names the computer, the credential, the target, what the agent calls itself and until when', () => {
  const made = card()
  assert.equal(made.title, 'An agent on Build box asks to use a credential')
  assert.equal(made.computer, 'Build box')
  assert.equal(made.credential, 'Staging login')
  assert.deepEqual(made.target, { label: 'Address', text: 'https://staging.example.com', cut: null })
  assert.equal(made.calls, 'Claude')
  assert.equal(made.waits, waitsUntil(900_000, 'en-GB'))
  assert.equal(made.said, 'An agent on Build box asks to use Staging login')
  assert.equal(made.said.includes('Claude') || made.said.includes('example.com'), false, 'no label, no target')
})

test('a computer the Snapshot does not have is not named', () => {
  const made = card(approval(), { spaces: [] })
  assert.equal(made.computer, null)
  assert.equal(made.title, 'An agent asks to use a credential')
  assert.equal(made.said, 'An agent asks to use Staging login')
})

test('each kind of target has its label and says what a session covers', () => {
  const of = (kind: 'origin' | 'host' | 'command') => {
    const made = card(approval({ target: { kind, text: 'x' } }))
    return [made.target.label, made.session]
  }
  const means = 'For this session means until pasokon restarts, for'
  assert.deepEqual(of('origin'), ['Address', `${means} this address only.`])
  assert.deepEqual(of('host'), ['Host', `${means} this host only.`])
  assert.deepEqual(of('command'), ['Command', `${means} this command only.`])
})

test('the three answers, all on, and no line of why', () => {
  assert.deepEqual(texts(), ['Deny', 'Allow once', 'Allow for this session'])
  assert.deepEqual(card().buttons.map((button) => button.answer), ['deny', 'once', 'session'])
  assert.deepEqual(offs(), [false, false, false])
  assert.equal(card().why, null)
})

test('how many wait is said only when more than one does', () => {
  assert.equal(card(approval(), { total: 1 }).count, null)
  assert.equal(card(approval(), { total: 3 }).count, '1 of 3')
})

test('a target of 200 characters is whole, and one of 201 shows its first 120 and last 60', () => {
  assert.equal(card(command('x'.repeat(200))).target.cut, null)
  assert.equal(card(command('x'.repeat(200))).showAll, false)
  const text = 'a'.repeat(120) + 'b'.repeat(21) + 'c'.repeat(60)
  const made = card(command(text))
  assert.deepEqual(made.target.cut, { head: 'a'.repeat(120), left: '… 21 characters left out …', tail: 'c'.repeat(60) })
  assert.equal(made.target.text, text, 'the whole text is still there to be shown')
  assert.equal(made.showAll, true)
})

test('characters outside the basic plane are counted and cut whole', () => {
  const wide = '𝒳'
  assert.equal(wide.length, 2)
  assert.equal(card(command(wide.repeat(200))).target.cut, null)
  const { cut } = card(command(wide.repeat(201))).target
  assert.equal(cut!.head, wide.repeat(120))
  assert.equal(cut!.left, '… 21 characters left out …')
  assert.equal(cut!.tail, wide.repeat(60))
})

test('neither Allow is on before the whole text was asked for, and Deny is', () => {
  const long = command('y'.repeat(300))
  const cut = card(long)
  assert.deepEqual(offs(cut), [false, true, true])
  assert.equal(cut.why, 'Look at the whole text first.')
  const all = card(long, { whole: cut.key })
  assert.deepEqual(offs(all), [false, false, false])
  assert.deepEqual([all.target.cut, all.showAll, all.why], [null, false, null])
})

test('asking for one whole text does not unlock the next long one', () => {
  const first = card(command('y'.repeat(300)))
  const others = [
    command('y'.repeat(301)),
    { ...command('y'.repeat(300)), id: 'a2' },
    { ...command('y'.repeat(300)), spaceId: 'docs' },
    { ...command('y'.repeat(300)), agentLabel: 'Other' },
    { ...command('y'.repeat(300)), credential: { id: 'c1', name: 'Other login', kind: 'login' as const } },
    approval({ target: { kind: 'host', text: 'y'.repeat(300) } })
  ]
  for (const other of others) {
    const made = card(other, { whole: first.key })
    assert.notEqual(made.key, first.key)
    assert.deepEqual(offs(made), [false, true, true])
  }
})

test('with contact lost all three are off, and that is the reason given', () => {
  const made = card(command('y'.repeat(300)), { lost: true })
  assert.deepEqual(offs(made), [true, true, true])
  assert.equal(made.why, 'Lost contact')
  assert.deepEqual(offs(card(approval(), { lost: true })), [true, true, true])
})

test('an answer on its way turns all off, and only the pressed button says so', () => {
  const denying = card(approval(), { pending: 'deny' })
  assert.deepEqual(texts(denying), ['Denying…', 'Allow once', 'Allow for this session'])
  assert.deepEqual(offs(denying), [true, true, true])
  assert.deepEqual(texts(card(approval(), { pending: 'once' })), ['Deny', 'Allowing…', 'Allow for this session'])
  assert.deepEqual(texts(card(approval(), { pending: 'session' })), ['Deny', 'Allow once', 'Allowing…'])
})
