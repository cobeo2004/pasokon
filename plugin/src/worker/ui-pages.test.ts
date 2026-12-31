import { assert, test } from 'orca/testing'
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

const readPage = (relative: string): string =>
  readFileSync(fileURLToPath(new URL(relative, import.meta.url)), 'utf8')

function stylesheets(pageUrl: URL): string[] {
  const html = readFileSync(fileURLToPath(pageUrl), 'utf8')
  const links: string[] = []
  const link = /<link\s+rel="stylesheet"\s+href="([^"]+)"\s*\/?>/g
  for (const match of html.matchAll(link)) links.push(new URL(match[1]!, pageUrl).href)
  return links
}

const REAL_PANEL = new URL('../ui/panel/index.html', import.meta.url)
const REAL_TAB = new URL('../ui/tab/index.html', import.meta.url)
const FIXTURE_PANEL = new URL('../../test-fixture/pages/panel.html', import.meta.url)
const FIXTURE_TAB = new URL('../../test-fixture/pages/tab.html', import.meta.url)

test('each real page links the same stylesheets as its fixture page, as resolved paths', () => {
  assert.deepEqual(stylesheets(REAL_PANEL), stylesheets(FIXTURE_PANEL))
  assert.deepEqual(stylesheets(REAL_TAB), stylesheets(FIXTURE_TAB))
  assert.ok(stylesheets(REAL_PANEL).length > 0)
  assert.ok(stylesheets(REAL_TAB).length > 0)
})

test('the real pages load their main modules', () => {
  assert.ok(readPage('../ui/panel/index.html').includes('src="./main.ts"'))
  assert.ok(readPage('../ui/tab/index.html').includes('src="./main.ts"'))
  assert.ok(readPage('../ui/panel/main.ts').includes("from './panel.ts'"))
  assert.ok(readPage('../ui/tab/main.ts').includes("from './tab.ts'"))
})
