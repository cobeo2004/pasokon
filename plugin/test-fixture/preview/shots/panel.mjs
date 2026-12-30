// The sidebar panel: each state at 280, 340 and 480 px, light and dark.

const openMenu = [{ click: '.pk-menu > button' }, { wait: 300 }]
const askDelete = [...openMenu, { key: 'End' }, { key: 'Enter' }]

/** Past a heartbeat that goes unanswered, so contact counts as lost. */
const loseContact = [{ wait: 1000 }, { fixture: { name: 'fixture.act', input: { do: 'offline' } } }, { wait: 6000 }]

/** [name, scenario, what is done first] */
const STATES = [
  ['01-agent-working', 'agent-working'],
  ['02-agent-asks', 'agent-asks'],
  ['03-another-needs-you', 'another-asks'],
  ['04-human-in-control', 'human-in-control'],
  ['05-suspended', 'suspended'],
  ['06-failed', 'failed-space'],
  ['07-busy', 'status-busy'],
  ['08-menu-open', 'agent-working', openMenu],
  ['09-delete-question', 'agent-working', askDelete],
  ['10-six-computers', 'six-computers'],
  ['11-no-computer-yet', 'empty'],
  ['12-not-local', 'not-local'],
  ['13-no-workspace', 'no-workspace'],
  ['14-not-ready', 'not-ready'],
  ['15-not-ready-in-control', 'not-ready-in-control'],
  ['16-lost-contact-menu', 'agent-working', [...loseContact, ...openMenu]],
  ['17-lost-contact-no-computer', 'empty', loseContact],
  ['18-not-ready-lost-contact', 'not-ready-in-control', loseContact]
]

/** Under load the first picture can take more than a second to be drawn. */
const SETTLE_MS = 1800

export default ['light', 'dark'].flatMap((theme) =>
  [280, 340, 480].flatMap((width) =>
    STATES.map(([state, scenario, steps = []]) => ({
      name: `sidebar-${theme}-${width}-${state}`,
      page: 'panel',
      width,
      theme,
      scenario,
      act: steps,
      wait: SETTLE_MS
    }))
  )
)
