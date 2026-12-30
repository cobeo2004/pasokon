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

const act = (input) => ({ fixture: { name: 'fixture.act', input } })
const press = (selector) => [{ click: selector }, { wait: 300 }]
const newComputer = press('.pk-new > button')
const remote = [...newComputer, { type: 'Build box' }, ...press('#pk-where-remote')]
const create = press('.pk-form .pk-button--primary')
const startOverPicture = press('.pk-overlay .pk-actions .pk-button')
const noMemory = act({ do: 'refuse', code: 'not_enough_memory', message: 'Not enough memory to start another computer.' })
const openLogs = [...openMenu, ...press('.pk-menu-item:nth-child(2)')]
const orphanButton = (n) => press(`.pk-orphan .pk-actions button:nth-child(${n})`)

/** The sidebar's own parts, after the states above. */
const PARTS = [
  ['19-setup-blocked', 'blocked-setup'],
  ['20-setup-checking', 'checking'],
  ['21-setup-downloading', 'downloading'],
  ['22-setup-long-command', 'long-setup'],
  ['23-form-docker', 'status-running', [...newComputer, { type: 'Scratch' }]],
  [
    '24-form-remote',
    'status-running',
    [...remote, ...press('#pk-new-address'), { type: 'https://box.example' }, ...press('#pk-new-token'), { type: 'secret' }]
  ],
  ['25-form-errors', 'status-running', [...newComputer, ...press('#pk-where-remote'), ...create]],
  [
    '26-form-refused',
    'status-running',
    [
      ...remote,
      ...press('#pk-new-address'),
      { type: 'https://box.example' },
      ...press('#pk-new-token'),
      { type: 'secret' },
      act({ do: 'refuse', code: 'invalid_input', message: 'That address did not answer.' }),
      ...create
    ]
  ],
  ['27-no-room-limit', 'limit-reached', startOverPicture],
  ['28-no-room-memory', 'limit-reached', [noMemory, ...startOverPicture]],
  ['29-no-room-stop-question', 'limit-reached', [noMemory, ...startOverPicture, ...press('.pk-room-row button')]],
  ['30-left-over', 'orphans'],
  ['31-left-over-stop-question', 'orphans', orphanButton(2)],
  ['32-left-over-delete-question', 'orphans', orphanButton(3)],
  ['33-removed-workspace', 'removed-workspace'],
  ['34-removed-delete-question', 'removed-workspace', press('.pk-removed .pk-actions button:nth-child(2)')],
  ['35-logs', 'agent-working', openLogs],
  ['36-logs-empty', 'agent-working', [act({ do: 'logs', lines: [] }), ...openLogs]],
  [
    '37-logs-truncated',
    'agent-working',
    [
      act({
        do: 'logs',
        lines: Array.from({ length: 40 }, (_, i) => `2026-12-30T10:00:${String(i).padStart(2, '0')}Z desktop: line ${i} of the log`),
        truncated: true
      }),
      ...openLogs
    ]
  ],
  ['38-setup-lost-contact', 'blocked-setup', loseContact],
  ['39-take-control-start-refused', 'paused-while-full', press('.pk-take')],
  ['40-long-names', 'long-names'],
  [
    '41-no-room-reset-question',
    'agent-working',
    [
      noMemory,
      ...openMenu,
      // The sixth item of a running computer's menu is Reset.
      ...press('.pk-menu-item:nth-child(6)'),
      ...press('.pk-shown .pk-actions-box .pk-button--danger'),
      ...press('.pk-room .pk-actions button:nth-child(1)')
    ]
  ],
  ['42-fixes-closed', 'needs-fixing'],
  ['43-fixes-open', 'needs-fixing', press('.pk-fixes > button')],
  [
    '44-fixes-downloading',
    'needs-fixing',
    [...press('.pk-fixes > button'), { fixture: { name: 'fixture.set', input: { name: 'fixing' } } }, { wait: 300 }]
  ]
]

/** Under load the first picture can take more than a second to be drawn. */
const SETTLE_MS = 1800

const shots = (widths, states) =>
  ['light', 'dark'].flatMap((theme) =>
    widths.flatMap((width) =>
      states.map(([state, scenario, steps = []]) => ({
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

export default [...shots([280, 340, 480], STATES), ...shots([280, 340], PARTS)]
