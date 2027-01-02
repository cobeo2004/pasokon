// What the agent does, drawn over the picture: where it lands, what it lets through, and when it goes.

import assert from 'node:assert/strict'
import { setTimeout as sleep } from 'node:timers/promises'
import { at, check, control, count, HELD, LIVE, picture, sent, short, until } from './harness.mjs'

const tell = (page, actions) => page.act({ fixture: { name: 'fixture.act', input: { do: 'agent', actions } } })
const click = (x, y) => ({ kind: 'click', x, y })
const drag = (x, y, toX, toY) => ({ kind: 'drag', x, y, toX, toY })
const onShow = (selector) => `Boolean(document.querySelector('${selector}')?.getClientRects().length)`
const box = (page, selector) =>
  page.evaluate(`(() => { const r = document.querySelector('${selector}').getBoundingClientRect()
    return { left: r.left, top: r.top, width: r.width, height: r.height, right: r.right, bottom: r.bottom } })()`)
/** The drawn arrow's tip: the top left of its path. */
const tip = async (page) => {
  const arrow = await box(page, '.pk-agent-pointer path')
  return [arrow.left, arrow.top]
}
const near = (got, want, what) =>
  assert.ok(Math.hypot(got[0] - want[0], got[1] - want[1]) <= 1.5, `${what}: ${got} is not at ${want}`)
/** Where the word stands from the drawn tip. */
const wordFromTip = async (page) => {
  const [[x, y], pill] = [await tip(page), await box(page, '.pk-agent-pill')]
  return [pill.left - x, pill.top - y]
}
/** Holds every move and animation at this time into it. */
const holdAt = (page, ms) => page.evaluate(`for (const moving of document.getAnimations()) { moving.pause(); moving.currentTime = ${ms} }`)

async function shown(page, actions) {
  await page.waitFor(LIVE, { what: 'a picture' })
  await tell(page, actions)
  await page.waitFor(onShow('.pk-agent-pointer'), { what: 'the pointer' })
}

const SHAPES = {
  'the panel at 300 wide': { width: 300 },
  'a tab with bands above and below': { page: 'tab', width: 900, height: 900 },
  'a tab with bands at the sides': { page: 'tab', width: 1280, height: 480 }
}

for (const [shape, options] of Object.entries(SHAPES)) {
  check(`${shape}: the agent's tip is where a person's click at the same place is sent`, options, async (page) => {
    await shown(page, [click(0.3, 0.7)])
    await sleep(200)
    const rect = await picture(page)
    const canvas = await box(page, '.pk-canvas')
    if (options.page === 'tab') assert.ok(canvas.width - rect.width > 40 || canvas.height - rect.height > 40, 'letterboxed')
    const found = await tip(page)
    near(found, at(rect, 0.3, 0.7), 'the tip')

    // Taking control may move the picture, so the tip goes over as a fraction of it.
    const fraction = [(found[0] - rect.left) / rect.width, (found[1] - rect.top) / rect.height]
    await control(page)
    const now = await picture(page)
    await page.act({ click: at(now, ...fraction) })
    const press = await until('the press', async () => sent(await page.calls()).find((event) => event.kind === 'button'))
    near([press.x * now.width, press.y * now.height], [0.3 * now.width, 0.7 * now.height], 'what is sent')
  })
}

for (const [kind, options, sizes] of [
  ['the panel', { width: 300 }, [[480, 720], [340, 500]]],
  ['the tab', { page: 'tab', width: 1280, height: 700 }, [[900, 900], [1280, 480], [700, 700]]]
]) {
  check(`${kind}: it keeps its place when the frame is resized while it shows`, options, async (page) => {
    await shown(page, [click(0.8, 0.2)])
    for (const size of sizes) {
      await page.act({ resize: size })
      await sleep(150)
      const rect = await picture(page)
      near(await tip(page), at(rect, 0.8, 0.2), `the tip at ${size}`)
      const layer = await box(page, '.pk-agent')
      near([layer.left, layer.top], [rect.left, rect.top], `the layer at ${size}`)
      near([layer.width, layer.height], [rect.width, rect.height], `the layer's size at ${size}`)
    }
  })
}

/** A spot on each mark: the arrow's middle, the ring's left edge and the word's middle. */
const SPOTS = {
  pointer: ['.pk-agent-pointer svg', 0.3],
  ring: ['.pk-agent-ring', 0.05],
  word: ['.pk-agent-pill', 0.5]
}

for (const [mark, [selector, across]] of Object.entries(SPOTS)) {
  check(`a click through the agent's ${mark} takes control, and in control reaches the picture`, { width: 480 }, async (page) => {
    await shown(page, [click(0.5, 0.5)])
    const found = await box(page, selector)
    const spot = [found.left + found.width * across, found.top + found.height / 2]
    const under = () => page.evaluate(`document.elementFromPoint(${spot}).className`)
    assert.equal(await under(), 'pk-canvas')
    await page.act({ click: spot })
    await page.waitFor(HELD, { what: 'control' })
    assert.equal(count(await page.calls(), 'lease.take'), 1)

    // It is gone in control. Put back by hand, it still lets the press through.
    await page.evaluate(`(() => {
      const layer = document.querySelector('.pk-agent')
      const ring = Object.assign(document.createElement('div'), { className: 'pk-agent-ring' })
      Object.assign(ring.style, { left: '50%', top: '50%' })
      layer.append(ring)
      for (const node of [layer, ...layer.children]) node.hidden = false
    })()`)
    assert.equal(await under(), 'pk-canvas')
    await page.clearCalls()
    await page.act({ click: spot })
    await until('the press', async () => sent(await page.calls()).map(short).includes('left-'))
  })
}

for (const [kind, options] of [['the panel', { width: 300 }], ['the tab', { page: 'tab' }]]) {
  check(`${kind}: Tab never stops on what the agent's pointer draws`, options, async (page) => {
    await shown(page, [click(0.5, 0.5)])
    const stops = []
    for (let i = 0; i < 24; i++) {
      if (i % 8 === 0) await tell(page, [click(0.5, 0.5)])
      await page.act({ key: 'Tab' })
      stops.push(await page.evaluate(`document.activeElement.closest('.pk-agent') ? 'agent' : document.activeElement.className`))
    }
    assert.ok(stops.some((stop) => String(stop).includes('pk-canvas')), 'Tab did pass the picture')
    assert.ok(!stops.includes('agent'))
  })
}

for (const [shape, options] of Object.entries(SHAPES)) {
  check(`${shape}: the word is whole in every corner, and with no place`, options, async (page) => {
    await page.waitFor(LIVE, { what: 'a picture' })
    for (const [i, [x, y]] of [[0, 0], [1, 0], [0, 1], [1, 1], [null, null]].entries()) {
      const [kind, word] = i % 2 ? ['right_click', 'Right-click'] : ['double_click', 'Double-click']
      await tell(page, [{ kind, x, y }])
      await page.waitFor(`document.querySelector('.pk-agent-pill')?.textContent === '${word}'`, { what: word })
      const pill = await box(page, '.pk-agent-pill')
      const rect = await picture(page)
      const room = [pill.left - rect.left, pill.top - rect.top, rect.left + rect.width - pill.right, rect.top + rect.height - pill.bottom]
      assert.ok(room.every((px) => px >= 3.9), `at ${x}, ${y} the word has ${room} px around it`)
      assert.ok(pill.height < 24, 'one line')
    }
  })
}

check('with motion, a drag glides from its start while its line grows', { page: 'tab' }, async (page) => {
  await shown(page, [click(0.2, 0.2)])
  await sleep(200)
  await tell(page, [drag(0.2, 0.2, 0.8, 0.8)])
  await sleep(100)
  const rect = await picture(page)
  const [x] = await tip(page)
  assert.ok(x > at(rect, 0.25, 0)[0] && x < at(rect, 0.75, 0)[0], `part way: ${x}`)
  const offset = Number.parseFloat(await page.evaluate(`getComputedStyle(document.querySelector('.pk-agent-line')).strokeDashoffset`))
  assert.ok(offset > 0 && offset < 1, `part drawn: ${offset}`)
  await sleep(500)
  near(await tip(page), at(rect, 0.8, 0.8), 'the end')
})

check('with motion, a drag takes its word with it', { page: 'tab' }, async (page) => {
  await shown(page, [click(0.2, 0.2)])
  await sleep(200)
  await tell(page, [drag(0.2, 0.2, 0.6, 0.6)])
  await page.waitFor(`document.querySelector('.pk-agent-pill')?.textContent === 'Drag'`, { what: 'the drag' })
  await holdAt(page, 200)
  const found = await tip(page)
  near(found, at(await picture(page), 0.4, 0.4), 'half way')
  near(await wordFromTip(page), [16, 18], 'the word from the tip')

  // After the drag a resize moves the word with the pointer, at once.
  await page.evaluate(`for (const moving of document.getAnimations()) moving.finish()`)
  await page.act({ resize: [900, 900] })
  await sleep(100)
  near(await wordFromTip(page), [16, 18], 'the word after a resize')
})

check('with motion, a resize during a drag leaves the arrow and its word beside each other', { page: 'tab', width: 1280, height: 700 }, async (page) => {
  await shown(page, [click(0.2, 0.2)])
  await sleep(200)
  await tell(page, [drag(0.2, 0.2, 0.6, 0.6)])
  await page.waitFor(`document.querySelector('.pk-agent-pill')?.textContent === 'Drag'`, { what: 'the drag' })
  await holdAt(page, 200)
  await page.act({ resize: [900, 900] })
  await sleep(100)
  near(await tip(page), at(await picture(page), 0.6, 0.6), 'the tip at the end')
  near(await wordFromTip(page), [16, 18], 'the word beside it')
})

check('a picture that changes shape in the same box takes the layer onto it', { page: 'tab' }, async (page) => {
  await shown(page, [click(0.8, 0.2)])
  // No more frames, or the next one painted gives the canvas its old shape back.
  await page.act({ fixture: { name: 'fixture.act', input: { do: 'stall' } } })
  await sleep(300)
  const canvas = await box(page, '.pk-canvas')
  await page.evaluate(`Object.assign(document.querySelector('.pk-canvas'), { width: 800, height: 800 })`)
  await sleep(100)
  assert.deepEqual(await box(page, '.pk-canvas'), canvas, 'the same box')
  const rect = await picture(page)
  const layer = await box(page, '.pk-agent')
  near([layer.left, layer.top], [rect.left, rect.top], 'the layer')
  near([layer.width, layer.height], [rect.width, rect.height], "the layer's size")
  near(await tip(page), at(rect, 0.8, 0.2), 'the tip')
})

for (const [kind, options] of [['the panel', { width: 300 }], ['the tab', { page: 'tab' }]]) {
  check(`${kind}: with motion reduced nothing runs, and each mark stands still for its time`, { ...options, reducedMotion: true }, async (page) => {
    const running = () => page.evaluate('document.getAnimations().length')
    await shown(page, [click(0.2, 0.2)])
    await tell(page, [drag(0.2, 0.2, 0.8, 0.8)])
    near(await tip(page), at(await picture(page), 0.8, 0.8), 'it jumps')
    assert.equal(await page.evaluate(`getComputedStyle(document.querySelector('.pk-agent-line')).strokeDasharray`), 'none')
    assert.equal(await running(), 0)

    await tell(page, [{ kind: 'double_click', x: 0.5, y: 0.5 }])
    const ring = await box(page, '.pk-agent-ring')
    assert.deepEqual([ring.width, ring.height], [24, 24])
    assert.equal(await page.evaluate(`getComputedStyle(document.querySelector('.pk-agent-ring')).opacity`), '1')
    assert.equal(await running(), 0)
    await sleep(700)
    assert.equal(await page.evaluate(`document.querySelectorAll('.pk-agent-ring, .pk-agent-line').length`), 0)
    assert.equal(await running(), 0)
  })

  check(`${kind}: it is gone 4 s after the last action`, options, async (page) => {
    await shown(page, [click(0.5, 0.5)])
    await sleep(2000)
    assert.ok(await page.evaluate(onShow('.pk-agent')))
    await sleep(2000)
    assert.equal(await page.evaluate(onShow('.pk-agent')), false)
  })
}
