// The one rule, on the whole sidebar: a secret is only the value of its own input, the draft being
// written and the one answer being read. Every value here is made up, and no assertion prints one:
// each compares a boolean or a count.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import { DRAFT_SECRETS } from '../../../protocol.ts'
import { settle } from '../../testing/fake-clock.ts'
import { useFakeDocument, type FakeElement } from '../../testing/fake-dom.ts'
import { press, seen } from '../../testing/fake-surface.ts'
import { credentialsPage, listOf, refusal, type CredentialsPage } from '../../testing/credentials-page.ts'
import { credential } from '../../testing/credentials.ts'
import { space } from '../../testing/snapshots.ts'
import { written } from '../../testing/written.ts'

const KEPT = { password: 'made-up-kept-password-41c8', totp: 'MADEUPKEPTSECRETAAAA' }
const TYPED = {
  password: 'made-up-typed-password-9d02',
  totp: 'MADEUPTYPEDSECRETBBB',
  token: 'made-up-typed-token-77ab',
  setting: 'made-up-typed-setting-05ef'
}
const ALL = [...Object.values(KEPT), ...Object.values(TYPED)]

const inText = (text: string) => ALL.filter((secret) => text.includes(secret)).length

/** The elements that hold a secret, in any property. `values` also counts what an input itself holds. */
function holding(node: FakeElement, values: boolean): number {
  const texts = Object.entries(node)
    .filter(([key]) => !['parent', 'ownerDocument', 'children'].includes(key))
    .filter(([key]) => values || !(key === 'value' && node.tagName === 'input'))
    .flatMap(([, v]) => (v instanceof Map ? [...v.values()] : v && typeof v === 'object' ? Object.values(v) : [v]))
  const here = texts.some((text) => typeof text === 'string' && inText(text) > 0) ? 1 : 0
  return node.children.reduce((sum, child) => sum + holding(child, values), here)
}

let page: ReturnType<typeof useFakeDocument>
let on: CredentialsPage
beforeEach(async () => {
  page = useFakeDocument()
  on = await credentialsPage(page.document, { spaces: [space('s1')] })
  on.secrets.set('credential:c1', JSON.stringify({ v: 1, fields: { kind: 'login', password: KEPT.password, totpSecret: KEPT.totp } }))
})
afterEach(() => page.restore())

const login = credential({ what: { kind: 'login', allowedOrigins: ['https://staging.example.com'], username: '', totp: true } })
const field = (id: string) => on.field(`pk-cred-${id}`)
const drafts = () => DRAFT_SECRETS.filter((key) => on.secrets.has(key)).length
const click = async (name: string) => (press(on.named(name)!), await settle())
const button = async (label: string) => (press(on.button(label, on.view())), await settle())

function type(input: FakeElement, text: string): void {
  input.value = text
  input.dispatch('input')
}

function choose(kind: string): void {
  const radio = on.view()!.all((node) => node.type === 'radio' && node.name === 'pk-cred-kind' && node.value === kind)[0]!
  radio.checked = true
  radio.dispatch('change')
}

/** Nothing outside an input's own value, and nothing in a request. */
function clean(step: string): void {
  assert.equal(holding(page.document.body, false), 0, `${step}: on the page`)
  assert.equal(inText(JSON.stringify(on.calls)), 0, `${step}: in a request`)
}

/** Nothing anywhere: not in an input, not in a draft. */
function gone(step: string): void {
  clean(step)
  assert.equal(holding(page.document.body, true), 0, `${step}: in an input`)
  assert.equal(drafts(), 0, `${step}: a draft is left`)
}

test('through show, hide, save, refusal and no answer a secret is only where it may be', async () => {
  const lines = await written(async () => {
    await on.open(login)
    press(on.named('Edit Staging login')!)
    gone('opened')

    await click('Show password')
    assert.equal(field('password').value === KEPT.password, true)
    clean('a saved one shown')
    await click('Show authenticator secret')
    assert.equal(field('password').value === '' && field('totp').value === KEPT.totp, true)
    clean('the other shown')
    await click('Hide authenticator secret')
    gone('hidden')

    type(field('password'), TYPED.password)
    await click('Show password')
    clean('a typed one shown')
    await button('Save')
    await on.answer(listOf(login))
    assert.equal(drafts(), 1)
    clean('on its way')
    await on.answer(refusal('Made-up refusal.'))
    assert.equal(drafts(), 0)
    clean('refused')

    await button('Save')
    await on.answer(listOf(login))
    await on.answer(Promise.reject(new Error(TYPED.password)))
    await on.answer(listOf(login))
    assert.equal(drafts(), 0)
    clean('not answered')

    await button('Save')
    await on.answer(listOf(login))
    for (const key of DRAFT_SECRETS) on.secrets.delete(key) // as the worker does
    await on.answer({ ok: true, value: { id: 'c1' } })
    await on.answer(listOf(login))
    gone('saved')
  })
  assert.equal(inText(lines.join(' ')), 0)
})

test('after Cancel what was typed for any kind is nowhere at all', async () => {
  const lines = await written(async () => {
    await on.open(login)
    const typed = {
      login: async () => {
        type(field('password'), TYPED.password)
        type(field('totp'), TYPED.totp)
        await click('Show password')
      },
      api_key: async () => {
        type(field('token'), TYPED.token)
        await click('Show key')
      },
      env_bundle: async () => {
        const [name, value] = on.view()!.all((node) => node.className === 'pk-setting' && seen(node))[0]!.all((node) => node.tagName === 'input')
        type(name!, 'API_TOKEN')
        type(value!, TYPED.setting)
        await click('Show value of API_TOKEN')
      }
    }
    for (const [kind, fill] of Object.entries(typed)) {
      await button('New credential')
      choose(kind)
      await fill()
      assert.equal(holding(page.document.body, true) > 0, true, kind)
      clean(kind)
      await button('Cancel')
      gone(kind)
    }
  })
  assert.equal(inText(lines.join(' ')), 0)
})

test('opening the logs, or a vault that goes, leaves a shown secret nowhere', async () => {
  await on.open(login)
  press(on.named('Edit Staging login')!)
  await click('Show password')
  press(on.button('More'))
  press(on.button('Logs'))
  await settle()
  gone('logs')

  press(on.opener())
  // The menu’s link and the logs are still waiting, ahead of the list.
  await on.answer(refusal('Made-up refusal.'))
  await on.answer(refusal('Made-up refusal.'))
  await on.answer(listOf(login))
  press(on.named('Edit Staging login')!)
  await click('Show password')
  assert.equal(field('password').value === KEPT.password, true)
  await on.next({ vault: null })
  gone('no vault')
})

test('a store or a request whose error quotes the secret leaves it out of what is said', async () => {
  const lines = await written(async () => {
    await on.open(login)
    await button('New credential')
    type(field('name'), 'Another')
    type(field('addresses'), 'https://example.com')
    type(field('password'), TYPED.password)
    on.secrets.set = (_key, text) => {
      throw new Error(`no room for ${text}`)
    }
    await button('Save')
    clean('the store failed')
    assert.equal(on.sent('credential.save').length, 0)
    await button('Cancel')
    gone('left')

    on.secrets.get = (key) => {
      throw new Error(`cannot read ${key} of ${KEPT.password}`)
    }
    press(on.named('Edit Staging login')!)
    await click('Show password')
    gone('a read that failed')
  })
  assert.equal(inText(lines.join(' ')), 0)
})
