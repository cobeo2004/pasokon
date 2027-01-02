// The logs of one computer, or its project's output, in the computers' place. Its lines are kept only
// while it is open.

import { answered } from '../../core/result.ts'
import { el, setText } from '../../view/elements/el.ts'
import type { Surface } from '../../view/surface/surface.ts'
import { focusBack, type Opened } from '../controls/focus.ts'
import { pressButton, turnOff } from '../controls/press-button.ts'
import { fileName, logsModel, saveText, type LogsSource } from './logs-model.ts'

/** How long "Saved" stays. */
const SAVED_MS = 4_000

type View = {
  spaceId: string
  source: LogsSource
  name: string
  lines: string[] | null
  truncated: boolean
  refused: string | null
  saved: 'saved' | 'failed' | null
}

export function createLogs(
  surface: Surface,
  {
    say,
    onToggle,
    onClosed
  }: {
    say: (text: string) => void
    /** It opened or closed, so what stands where it does has to be drawn again. */
    onToggle: () => void
    /** It had the focus, and it is not to go back to what opened it. */
    onClosed: () => void
  }
) {
  const window = surface.document.defaultView!
  const heading = el('h2', { class: 'pk-part-heading', id: 'pk-logs-title', tabIndex: -1 })
  const note = el('p', { class: 'pk-logs-note pk-muted' })
  const box = el('pre', { class: 'pk-logs-box', role: 'region', 'aria-labelledby': heading.id, tabIndex: 0 })
  const empty = el('p', { class: 'pk-muted' })
  const refused = el('p', { class: 'pk-error pk-refused' })
  const status = el('p', { class: 'pk-logs-note pk-muted' })
  const refresh = pressButton('Refresh', { target: () => view?.spaceId ?? '', run: () => void fetch() })
  const save = pressButton('Save…', { target: () => view?.spaceId ?? '', run: saveFile })
  const close = pressButton('Close', { target: () => view?.spaceId ?? '', run: () => shut(true) })
  const element = el(
    'section',
    { class: 'pk-part pk-logs', hidden: true },
    heading,
    note,
    box,
    empty,
    refused,
    status,
    el('div', { class: 'pk-actions' }, refresh, save, close)
  )

  let view: View | null = null
  let opened: Opened = { opener: null, shown: null }
  /** Counts requests, so only the latest answer is used. */
  let asked = 0
  let timer = 0

  const atEnd = () => box.scrollHeight - box.scrollTop - box.clientHeight < 2

  async function fetch(): Promise<void> {
    const of = view
    if (!of) return
    const mine = ++asked
    of.refused = null
    update()
    const request = of.source === 'output' ? 'project.output' : 'space.logs'
    const result = await answered(surface.request(request, { spaceId: of.spaceId }))
    if (view !== of || mine !== asked) return
    if (!result.ok) {
      of.refused = result.error.message
      say(result.error.message)
      return update()
    }
    // Someone reading further up is left where they are.
    const follow = of.lines === null || atEnd()
    of.lines = result.value.lines
    of.truncated = result.value.truncated
    update()
    if (follow) box.scrollTop = box.scrollHeight
  }

  function saved(of: View, how: NonNullable<View['saved']>): void {
    if (view !== of) return
    of.saved = how
    say(saveText(how, of.source))
    if (how === 'saved') timer = window.setTimeout(() => ((of.saved = null), update()), SAVED_MS)
    update()
  }

  function saveFile(): void {
    const of = view
    if (!of?.lines?.length) return
    window.clearTimeout(timer)
    of.saved = null
    // In the press itself: Orca refuses a save that does not come from one.
    const data = `${of.lines.join('\n')}\n`
    const answer = surface.saveFile({ suggestedName: fileName(of.name, of.source), mimeType: 'text/plain', data })
    update()
    answer.then(
      (result) => result.status === 'saved' && saved(of, 'saved'),
      () => saved(of, 'failed')
    )
  }

  /** `pressed`: the person closed it, with Close. */
  function shut(pressed = false): void {
    if (!view) return
    const inside = element.contains(surface.document.activeElement)
    // A request or a save still on its way keeps the view, but not the lines.
    view.lines = null
    view = null
    window.clearTimeout(timer)
    update()
    onToggle()
    if (!inside) return
    if (!focusBack(opened, { pressed, shown: surface.space?.id ?? null, body: surface.document.body })) onClosed()
  }

  function update(): void {
    const { snapshot, lost } = surface.store
    if (view && snapshot) {
      const found = snapshot.spaces.find((space) => space.id === view!.spaceId)
      if (!found) return shut()
      view.name = found.name
    }
    element.hidden = !view
    // Nothing of the lines stays behind once it is closed.
    if (!view) return setText(box, '')
    const model = logsModel({ ...view, lost })
    setText(heading, model.title)
    note.hidden = !model.note
    setText(note, model.note ?? '')
    box.hidden = !model.text
    setText(box, model.text)
    empty.hidden = !model.empty
    setText(empty, model.empty ?? '')
    refused.hidden = !model.refused
    setText(refused, model.refused ?? '')
    status.hidden = !model.status
    setText(status, model.status ?? '')
    turnOff(refresh, model.refresh.disabled)
    turnOff(save, model.save.disabled)
    turnOff(close, model.close.disabled)
  }

  return {
    element,
    update,
    get showing() {
      return view !== null
    },
    /** Puts the focus on its heading. */
    focus(): void {
      heading.focus()
    },
    /** Another view opens in its place. */
    close: () => shut(),
    open(spaceId: string, source: LogsSource = 'logs'): void {
      if (surface.store.lost) return
      // Output is asked for again: another run may have failed since.
      if (source === 'logs' && view?.spaceId === spaceId && view.source === source) return heading.focus()
      opened = { opener: surface.document.activeElement as HTMLElement | null, shown: surface.space?.id ?? null }
      window.clearTimeout(timer)
      if (view) view.lines = null
      view = { spaceId, source, name: '', lines: null, truncated: false, refused: null, saved: null }
      update()
      if (!view) return
      onToggle()
      heading.focus()
      void fetch()
    }
  }
}
