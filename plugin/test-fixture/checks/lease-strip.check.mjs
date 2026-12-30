// How the lease strip looks and what it shows.

import assert from 'node:assert/strict'
import { check, LIVE, textOf, reads } from './harness.mjs'

/** WCAG contrast of an element's text against the background it is drawn on. */
const contrast = (page, selector) =>
  page.evaluate(`(() => {
    const light = (css) => {
      const [r, g, b] = css.match(/[\\d.]+/g).slice(0, 3).map((v) => (v / 255 <= 0.04045 ? v / 255 / 12.92 : ((v / 255 + 0.055) / 1.055) ** 2.4))
      return 0.2126 * r + 0.7152 * g + 0.0722 * b
    }
    const node = document.querySelector('${selector}')
    let back = node
    while (getComputedStyle(back).backgroundColor === 'rgba(0, 0, 0, 0)') back = back.parentElement
    const [high, low] = [light(getComputedStyle(node).color), light(getComputedStyle(back).backgroundColor)].sort((a, b) => b - a)
    return (high + 0.05) / (low + 0.05)
  })()`)

/** A theme variable as `getComputedStyle` writes a colour. */
const colour = (page, variable) =>
  page.evaluate(`(() => {
    const node = document.body.appendChild(document.createElement('i'))
    node.style.background = 'var(${variable})'
    const found = getComputedStyle(node).backgroundColor
    node.remove()
    return found
  })()`)

for (const theme of ['light', 'dark']) {
  check(`a request for help has a filled Take Control, readable in ${theme}`, { scenario: 'lease-asks', theme }, async (page) => {
    await reads(page, '.pk-strip-text', 'Claude needs you')
    const background = (selector) => page.evaluate(`getComputedStyle(document.querySelector('${selector}')).backgroundColor`)
    assert.equal(await background('.pk-take'), await colour(page, '--orca-primary'), 'filled')
    assert.equal(await background('.pk-hand-back'), await colour(page, '--orca-secondary'))
    for (const selector of ['.pk-take', '.pk-hand-back', '.pk-strip-text', '.pk-strip-reason', '.pk-strip-waits']) {
      const found = await contrast(page, selector)
      assert.ok(found >= 4.5, `${selector} is ${found.toFixed(1)}:1`)
    }
  })
}

check('markup in a name, an agent or a reason shows as text', { scenario: 'markup-in-text', page: 'tab' }, async (page) => {
  await page.waitFor(LIVE)
  const reason = '<img src=x onerror="window.injected=true">'
  assert.equal(await textOf(page, '.pk-strip-reason'), reason)
  assert.equal(await textOf(page, '.pk-strip-text'), '<b>Claude</b> needs you')
  assert.equal(await textOf(page, '.pk-tab-name'), '<i>app</i>')
  assert.equal(await textOf(page, '[aria-live="assertive"]'), `<b>Claude</b> needs you. ${reason}`)
  assert.equal(await page.evaluate(`document.querySelectorAll('img, i, b').length`), 0)
  assert.equal(await page.evaluate(`window.injected === undefined`), true)
})

check('a second request in the same words is announced again', { scenario: 'lease-asks' }, async (page) => {
  const urgent = '[aria-live="assertive"]'
  await reads(page, '.pk-strip-text', 'Claude needs you')
  const words = await textOf(page, urgent)
  await page.act({ fixture: { name: 'fixture.set', input: { name: 'lease-agent-none' } } })
  await reads(page, '.pk-strip-text', 'No agent active')
  // A screen reader speaks what changes in the region: the same words must come as a new node.
  await page.evaluate(`window.spoken = []
    new MutationObserver((all) => spoken.push(...all.flatMap((m) => [...m.addedNodes].map((n) => n.textContent))))
      .observe(document.querySelector('${urgent}'), { childList: true })`)
  await page.act({ fixture: { name: 'fixture.set', input: { name: 'lease-asks' } } })
  await reads(page, '.pk-strip-text', 'Claude needs you')
  assert.deepEqual(await page.evaluate('spoken'), [words])
})
