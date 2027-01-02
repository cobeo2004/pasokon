// The Credentials view and its form in the sidebar, at 300 px, light and dark.

const press = (selector) => [{ click: selector }, { wait: 300 }]
const named = (name) => press(`[aria-label="${name}"]`)
const open = press('.pk-credentials-open')
const add = [...open, ...press('.pk-credentials-list > .pk-actions button:first-child')]
const kind = (value) => [...add, ...press(`#pk-cred-kind-${value}`)]
const edit = (name) => [...open, ...named(`Edit ${name}`)]
const save = press('.pk-credential-form .pk-button--primary')
const act = (input) => ({ fixture: { name: 'fixture.act', input } })
const refused = act({ do: 'refuse', code: 'credential_name_taken', message: 'Another credential already has that name.' })

/** [name, scenario, what is done first, more options] */
const STATES = [
  ['01-button', 'vault-some'],
  ['02-list', 'vault-some', open],
  ['03-empty', 'vault-empty', open],
  ['04-starting', 'vault-starting', open],
  ['05-unavailable', 'vault-unavailable', open],
  ['06-markup', 'vault-markup', open],
  ['07-many', 'vault-many', open, { height: 900 }],
  ['08-delete-question', 'vault-some', [...open, ...named('Delete Staging login…')]],
  ['09-refused-list', 'vault-some', [act({ do: 'refuse', code: 'backend_failed', message: "pasokon couldn't read the list." }), ...open]],
  ['10-new-login', 'vault-empty', add],
  ['11-new-api-key', 'vault-empty', kind('api_key')],
  ['12-new-test-settings', 'vault-empty', kind('env_bundle')],
  ['13-edit-login', 'vault-some', edit('Staging login')],
  ['14-edit-api-key', 'vault-some', edit('Payments test key')],
  ['15-edit-test-settings', 'vault-some', edit('Local settings')],
  ['16-password-shown', 'vault-some', [...edit('Staging login'), ...named('Show password')]],
  ['17-authenticator-removed', 'vault-some', [...edit('Staging login'), ...named('Remove authenticator secret')]],
  ['18-form-errors', 'vault-empty', [...add, ...save]],
  ['19-save-refused', 'vault-some', [...edit('Staging login'), refused, ...save]],
  ['20-lost-contact', 'vault-some', [...edit('Staging login'), act({ do: 'offline' }), { wait: 6500 }]]
]

export default ['light', 'dark'].flatMap((theme) =>
  STATES.map(([state, scenario, steps = [], more = {}]) => ({
    name: `credentials-${theme}-${state}`,
    page: 'panel',
    width: 300,
    theme,
    scenario,
    act: steps,
    ...more
  }))
)
