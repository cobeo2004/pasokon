// The states both surfaces share: each as the sidebar (280 px) and the full tab (1280 px), light and dark.

const act = (input) => ({ fixture: { name: 'fixture.act', input } })
const end = (why) => act({ do: 'end', why })
const stall = act({ do: 'stall' })
const take = { click: '.pk-take' }
const handBack = { click: '.pk-hand-back' }
// The sidebar's More, or the full tab's: the last of its three menus.
const menu = [{ click: '.pk-bar .pk-menu > button, .pk-tab-menus .pk-menu:last-child > button' }, { wait: 150 }]

/** [name, scenario, what is done first] */
const STATES = [
  ['01-lease-agent-none', 'lease-agent-none'],
  ['02-lease-agent-active', 'lease-agent-active'],
  ['03-lease-asks', 'lease-asks'],
  ['04-lease-human', 'lease-human'],
  ['05-lease-human-asked', 'lease-human-asked'],
  ['06-lease-human-timed-out', 'lease-human-timed-out'],
  ['07-hover-hint', 'lease-agent-active', [{ hover: '.pk-canvas' }]],
  ['08-taking-control', 'lease-agent-active', [{ hold: 'lease.take' }, take]],
  ['09-in-control-after-command-v', 'lease-agent-active', [take, { wait: 200 }, { key: 'Meta+v' }]],
  ['10-note-open', 'lease-human-asked', [handBack, { type: 'Signed in. Carry on with the tests.' }]],
  ['11-note-after-external-viewer', 'lease-agent-active', [take, { wait: 200 }, ...menu, { click: '.pk-menu-item' }, handBack]],
  ['12-handing-back', 'lease-human', [handBack, { hold: 'lease.handBack' }, { click: '.pk-send' }]],
  ['13-connecting', 'lease-agent-active', [stall, end('timed_out')]],
  ['14-picture-stopped', 'lease-agent-active', [stall, end('stream_failed')]],
  ['15-cant-show', 'lease-agent-active', [stall, end('stream_failed'), { wait: 300 }, end('stream_failed')]],
  ['16-displaced', 'lease-agent-active', [end('displaced')]],
  ['17-sidecar-lost', 'lease-agent-active', [end('sidecar_lost')]],
  // A first picture has to be there to be kept, and two heartbeats have to fail.
  ['18-lost-contact', 'lease-agent-active', [{ wait: 1000 }, act({ do: 'offline' }), { wait: 5000 }]],
  ['19-suspended-idle', 'status-suspended-idle'],
  ['20-suspended-person', 'status-suspended-person'],
  ['21-stopped', 'status-stopped'],
  ['22-busy', 'status-busy'],
  ['23-space-failed', 'status-failed'],
  ['24-stop-confirmation', 'status-suspended-idle', [{ click: '.pk-overlay .pk-actions .pk-button:nth-child(2)' }]],
  ['25-menu-open', 'lease-agent-active', menu],
  ['26-markup-as-text', 'markup-in-text'],
  ['27-no-such-computer', 'unknown-space'],
  ['28-no-computers', 'empty']
]

/** Under load the first picture can take more than a second to be drawn. */
const SETTLE_MS = 1800

export default ['light', 'dark'].flatMap((theme) =>
  [['panel', 280], ['tab', 1280]].flatMap(([page, width]) =>
    STATES.map(([state, scenario, steps = []]) => ({
      name: `${page}-${theme}-${state}`,
      page,
      width,
      theme,
      scenario,
      act: steps,
      wait: SETTLE_MS
    }))
  )
)
