// The full tab: each state at 1280, 700 and 400 px (where the toolbar takes two rows), light and
// dark, and the tightest of them at 320 px too.

const act = (input) => ({ fixture: { name: 'fixture.act', input } })
const wait = (ms) => ({ wait: ms })
const inControl = [{ click: '.pk-take' }, wait(400)]

// The Project menu is the first child, hidden for a computer with no project.
const MENU = { clipboard: 2, sendKeys: 3, more: 4 }
const open = (group) => [{ click: `.pk-tab-menus > .pk-menu:nth-child(${MENU[group]}) > button` }, wait(200)]
/** The item at this end of the open menu. */
const press = (end) => [{ click: `.pk-tab-menus .pk-menu-list:not([hidden]) .pk-menu-item:${end}-child` }, wait(400)]
/** The pointer on the picture beside a question: no hint may show there. */
const beside = (width) => [{ hover: [width * 0.1, 365] }, wait(200)]
/** The picture's own Stop, over a paused computer. */
const askStop = [{ click: '.pk-overlay .pk-actions button:last-child' }, wait(200)]

/** [name, scenario, what is done first at this width, other options] */
const STATES = [
  ['01-agent-working', 'agent-working'],
  ['02-agent-asks', 'agent-asks'],
  ['03-human-in-control', 'agent-working', () => inControl],
  ['04-note-open', 'lease-human-asked', () => [{ click: '.pk-hand-back' }, { type: 'Signed in. Carry on with the tests.' }]],
  ['05-clipboard-open', 'agent-working', () => [...inControl, ...open('clipboard')]],
  ['06-send-keys-open', 'agent-working', () => [...inControl, ...open('sendKeys')]],
  ['07-more-open', 'agent-working', () => [...open('more'), wait(300)]],
  ['08-sent', 'agent-working', () => [...inControl, ...open('clipboard'), ...press('first')]],
  ['09-reset-question', 'agent-working', (width) => [...open('more'), ...press('last'), ...beside(width)]],
  ['10-suspended', 'suspended'],
  ['11-failed', 'failed-space'],
  ['12-displaced', 'agent-working', () => [wait(500), act({ do: 'end', why: 'displaced' })]],
  // A first picture has to be there to be kept, and two heartbeats have to fail.
  ['13-lost-contact', 'agent-working', () => [wait(1000), act({ do: 'offline' }), wait(6000)]],
  ['14-unknown-space', 'unknown-space'],
  ['15-unreadable-file', 'agent-working', undefined, { file: 'not a computer' }],
  ['16-long-name', 'long-name'],
  ['17-blocked', 'not-ready'],
  ['18-checking', 'checking'],
  ['19-blocked-in-control', 'not-ready-in-control'],
  ['20-two-questions', 'status-suspended-idle', () => [...askStop, ...open('more'), ...press('last')]]
]
const AT_320 = ['01', '03', '05', '06', '07', '09', '16', '17']

/** Under load the first picture can take more than a second to be drawn. */
const SETTLE_MS = 1800

const shotsAt = (theme, width, states) =>
  states.map(([state, scenario, steps = () => [], more = {}]) => ({
    name: `full-tab-${theme}-${width}-${state}`,
    page: 'tab',
    width,
    theme,
    scenario,
    act: steps(width),
    wait: SETTLE_MS,
    ...more
  }))

export default ['light', 'dark'].flatMap((theme) => [
  ...[1280, 700, 400].flatMap((width) => shotsAt(theme, width, STATES)),
  ...shotsAt(theme, 320, STATES.filter(([state]) => AT_320.includes(state.slice(0, 2))))
])
