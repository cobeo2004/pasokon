// The full tab's Project menu, from a first sync to a narrow frame of long names.
import assert from 'node:assert/strict'
import { check, focused, LIVE, reads } from './harness.mjs'
import { again, IN_CONTROL, ran, slow } from './project-steps.mjs'
import { onShow } from './sidebar-steps.mjs'
import { choose, GROUPS, listed, listInFrame, nothingSticksOut, open, press, row } from './tab-page.mjs'

const tab = (name, scenario, run, width = 1280) => check(`project: ${name} (tab, ${width})`, { page: 'tab', width, scenario, file: '{"version":1,"spaceId":"app"}' }, run)
const dismiss = 'Dismiss: The project setup failed.'

tab('the menu syncs from not synced to synced', 'project-new', async (page) => {
  await page.waitFor(LIVE)
  await open(page, 'Project')
  assert.deepEqual(await listed(page), [['Sync app', 'Not synced yet', false]])
  await page.act(slow(1500))
  await press(page, row('Sync app'))
  await page.act(again)
  await open(page, 'Project')
  assert.deepEqual(await listed(page), [['Cancel', 'Checking what changed…', false]])
  await page.waitFor(`Boolean(${row('Sync app again')})`, { ms: 8000, what: 'the sync to end' })
  assert.match((await listed(page))[0][1], /^Synced app .*, 412 files$/)
})

tab('Cancel from the menu ends the job and says nothing', 'project-synced', async (page) => {
  await page.waitFor(LIVE)
  await page.act(slow(5000))
  await page.clearCalls()
  await choose(page, 'Project', 'Sync app again')
  await page.act(again)
  await choose(page, 'Project', 'Cancel')
  await open(page, 'Project')
  await page.waitFor(`Boolean(${row('Sync app again')})`, { what: 'the job to end' })
  assert.equal(await page.evaluate(`document.querySelector('.pk-tab-message').textContent`), '')
  assert.deepEqual(await ran(page), [['sync', 'ws-app'], ['cancel', null]])
})

tab('the question lies over the picture, one at a time with More’s, and the picture is inert', 'project-other-workspace', async (page) => {
  await page.waitFor(LIVE)
  await page.clearCalls()
  const asked = () => onShow(page, '.pk-tab-question .pk-confirm p')
  /** Where the focus is, and whether the picture is out of reach. */
  const held = async () => [await focused(page), await page.evaluate(`document.querySelector('.pk-screen').inert`)]
  await choose(page, 'Project', 'Sync docs')
  assert.match((await asked()).join(), /^Replace app with docs/)
  assert.deepEqual(await held(), ['Cancel', true])
  await page.act({ key: 'Escape' })
  assert.deepEqual(await held(), ['Project', false])
  await choose(page, 'More', 'Reset…')
  await choose(page, 'Project', 'Sync docs')
  assert.deepEqual([(await asked()).length, await held()], [1, ['Cancel', true]])
  await page.act({ key: 'Tab' })
  await page.act({ key: 'Enter' })
  await page.waitFor(`!document.querySelector('.pk-screen').inert`, { what: 'the picture to be reachable' })
  assert.deepEqual([await ran(page), await asked()], [[['sync', 'ws-docs']], []])
})

tab('Take Control during a copy cancels it and says why', 'project-synced', async (page) => {
  await page.waitFor(LIVE)
  await page.act(slow(5000))
  await choose(page, 'Project', 'Sync app again')
  await page.act({ click: '.pk-take' })
  await reads(page, '.pk-tab-message', IN_CONTROL)
  await page.act(again)
  await open(page, 'Project')
  const items = await listed(page)
  assert.deepEqual(items[0].slice(1), ['Hand back first', true])
  assert.equal(items.at(-1)[0], `Dismiss: ${IN_CONTROL}`)
})

tab('a failure is dismissed from the menu', 'project-failed', async (page) => {
  await page.waitFor(LIVE)
  await open(page, 'Project')
  assert.deepEqual((await listed(page)).at(-1), [dismiss, 'Open pasokon in the sidebar to see the output.', false])
  await press(page, row(dismiss))
  await open(page, 'Project')
  await page.waitFor(`!${row(dismiss)}`, { what: 'the failure to go' })
})

tab('what the project says is text, and the menu lies inside a 320 px tab', 'project-markup', async (page) => {
  await page.waitFor(LIVE)
  await nothingSticksOut(page, 'with the menu closed')
  await open(page, 'Project')
  await listInFrame(page, 'the Project menu')
  assert.equal(await page.evaluate(`((list) => list.scrollWidth - list.clientWidth)(document.querySelector('.pk-menu-list:not([hidden])'))`), 0)
  assert.equal(await page.evaluate(`document.querySelectorAll('.pk-menu-list :is(a, b, i, u, img, script)').length`), 0)
  assert.ok((await listed(page)).some(([label]) => label.includes('<img src=x')))
}, 320)

for (const width of [280, 320, 480, 520]) {
  tab('each of the four menus lies inside the frame', 'project-ready', async (page) => {
    await page.waitFor(LIVE)
    for (const group of ['Project', ...GROUPS]) {
      await open(page, group)
      await listInFrame(page, `${group} at ${width}`)
      await page.act({ key: 'Escape' })
    }
  }, width)
}
