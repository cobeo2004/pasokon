// The approval card, session approvals and a removed workspace's credentials: the sidebar at 300 px
// and the full tab, light and dark.

const open = [{ click: '.pk-credentials-open' }, { wait: 400 }]
const button = (selector) => [{ click: selector }, { wait: 400 }]
const act = (input) => ({ fixture: { name: 'fixture.act', input } })
const ended = act({ do: 'approval_end', id: 'made-up-approval-1' })
const refuse = act({ do: 'refuse', code: 'backend_failed', message: "pasokon couldn't take that answer." })
/** The second button of the card is Allow once, once its first second is over. */
const once = [{ wait: 1200 }, { click: '.pk-approval .pk-actions button:nth-child(2)' }, { wait: 400 }]

/** [name, scenario, what is done first, pages] */
const STATES = [
  ['01-login', 'approval-login'],
  ['02-key', 'approval-key'],
  ['03-command', 'approval-command'],
  ['04-long-command', 'approval-long-command'],
  ['05-long-command-whole', 'approval-long-command', button('.pk-approval > .pk-approval-ask > .pk-button')],
  ['06-three', 'approval-three'],
  ['07-other-computer', 'approval-other-computer'],
  ['08-markup', 'approval-markup'],
  ['09-pending', 'approval-login', [{ hold: 'credential.answer' }, ...once]],
  ['10-refused', 'approval-login', [refuse, ...once]],
  ['11-ended', 'approval-login', [ended, { wait: 300 }]],
  ['12-vault-grants', 'vault-grants'],
  ['13-vault-grants-open', 'vault-grants', open, ['panel']],
  ['14-vault-left-over', 'vault-left-over'],
  ['15-vault-left-over-open', 'vault-left-over', open, ['panel']],
  ['16-vault-left-over-delete', 'vault-left-over', [...open, ...button('.pk-left-overs button:nth-of-type(2)')], ['panel']]
]

/** Under load the first picture can take more than a second to be drawn. */
const SETTLE_MS = 1800

export default ['light', 'dark'].flatMap((theme) =>
  [['panel', 300], ['tab', 1280]].flatMap(([page, width]) =>
    STATES.filter(([, , , pages]) => !pages || pages.includes(page)).map(([state, scenario, steps = []]) => ({
      name: `approvals-${page}-${theme}-${state}`,
      page,
      width,
      theme,
      scenario,
      act: steps,
      wait: SETTLE_MS
    }))
  )
)
