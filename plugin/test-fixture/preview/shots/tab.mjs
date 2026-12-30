// The full tab: each state at 1280 px (three menus) and at 700 px (everything in More), light and dark.

const act = (input) => ({ fixture: { name: 'fixture.act', input } })
const wait = (ms) => ({ wait: ms })
const inControl = [{ click: '.pk-take' }, wait(400)]

const MENU = { clipboard: 1, sendKeys: 2, more: 3 }
/** Opens the menu that has the group's items: its own when wide, More when narrow. */
const open = (width, group) => [
  { click: `.pk-tab-menus > .pk-menu:nth-child(${width < 720 ? MENU.more : MENU[group]}) > button` },
  wait(200)
]
/** The item at this end of the open menu. */
const press = (end) => [{ click: `.pk-tab-menus .pk-menu-list:not([hidden]) .pk-menu-item:${end}-child` }, wait(400)]
const downTo = (presses) => Array.from({ length: presses }, () => ({ key: 'ArrowDown' }))

/** [name, scenario, what is done first at this width, other options] */
const STATES = [
  ['01-agent-working', 'agent-working'],
  ['02-agent-asks', 'agent-asks'],
  ['03-human-in-control', 'agent-working', () => inControl],
  ['04-note-open', 'lease-human-asked', () => [{ click: '.pk-hand-back' }, { type: 'Signed in. Carry on with the tests.' }]],
  ['05-clipboard-open', 'agent-working', (width) => [...inControl, ...open(width, 'clipboard')]],
  // In More the chords follow the two Clipboard items.
  ['06-send-keys-open', 'agent-working', (width) => [...inControl, ...open(width, 'sendKeys'), ...downTo(width < 720 ? 2 : 0)]],
  ['07-more-open', 'agent-working', (width) => [...open(width, 'more'), wait(300)]],
  ['08-sent', 'agent-working', (width) => [...inControl, ...open(width, 'clipboard'), ...press('first')]],
  ['09-reset-question', 'agent-working', (width) => [...open(width, 'more'), ...press('last')]],
  ['10-suspended', 'suspended'],
  ['11-failed', 'failed-space'],
  ['12-displaced', 'agent-working', () => [wait(500), act({ do: 'end', why: 'displaced' })]],
  // A first picture has to be there to be kept, and two heartbeats have to fail.
  ['13-lost-contact', 'agent-working', () => [wait(1000), act({ do: 'offline' }), wait(6000)]],
  ['14-unknown-space', 'unknown-space'],
  ['15-unreadable-file', 'agent-working', undefined, { file: 'not a computer' }],
  ['16-long-name', 'long-name']
]

/** Under load the first picture can take more than a second to be drawn. */
const SETTLE_MS = 1800

export default ['light', 'dark'].flatMap((theme) =>
  [1280, 700].flatMap((width) =>
    STATES.map(([state, scenario, steps = () => [], more = {}]) => ({
      name: `full-tab-${theme}-${width}-${state}`,
      page: 'tab',
      width,
      theme,
      scenario,
      act: steps(width),
      wait: SETTLE_MS,
      ...more
    }))
  )
)
