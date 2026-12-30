import { startPanel } from '../../src/ui/panel/panel.ts'
import { el } from '../../src/ui/view/elements/el.ts'

startPanel({ orca, document })
// The preview waits for this mark to know that a fixture page has started.
document.body.append(el('div', { class: 'fx-head', hidden: true }))
