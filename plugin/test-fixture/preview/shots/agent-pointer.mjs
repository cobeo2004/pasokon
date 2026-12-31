// What the agent does over the picture: the sidebar at 300 and 480 px and the full tab, light and dark.
// A mark that moves is held part way through, so that a still shows it.

const tell = (action) => ({ fixture: { name: 'fixture.act', input: { do: 'agent', actions: [action] } } })

/** [name, what the agent does, how far into its movement the picture is taken] */
const MOMENTS = [
  ['click-middle', { kind: 'click', x: 0.5, y: 0.5 }, 150],
  ['click-corner', { kind: 'click', x: 0.97, y: 0.97 }, 150],
  ['drag', { kind: 'drag', x: 0.2, y: 0.3, toX: 0.7, toY: 0.65 }, 250],
  ['typing', { kind: 'type', x: 0.4, y: 0.45 }, 150],
  ['double-click', { kind: 'double_click', x: 0.6, y: 0.4 }, 230],
  ['typing-no-place', { kind: 'type', x: null, y: null }, 150]
]

const PLACES = [
  ['panel-300', { page: 'panel', width: 300 }],
  ['panel-480', { page: 'panel', width: 480 }],
  ['tab', { page: 'tab', width: 1280 }]
]

export default MOMENTS.flatMap(([moment, action, at]) =>
  PLACES.flatMap(([place, options]) =>
    ['light', 'dark'].map((theme) => ({
      name: `agent-pointer-${moment}-${place}-${theme}`,
      scenario: 'agent-working',
      theme,
      ...options,
      wait: 1200,
      settle: 0,
      act: [tell(action), { freeze: at }]
    }))
  )
)
