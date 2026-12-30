// The preview's own file server.

import assert from 'node:assert/strict'
import { check } from './harness.mjs'

check('a path that cannot be decoded gets 400 from the preview server', {}, async (page) => {
  const origin = await page.evaluate('location.origin')
  for (const path of ['/%E0%A4%A', '//']) assert.equal((await fetch(origin + path)).status, 400, path)
})
