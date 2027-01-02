// The sidebar panel (ui-plan section 8): one column, from the top a question about a credential, the
// Space that needs the person, the shown Space, then the computers. Each part has a pure model that
// says what it shows.

import type { OrcaFrameApi } from 'orca/frame'
import { selectSpace } from '../core/state/selection.ts'
import { createApproval } from '../view/approval/approval.ts'
import { moveFocusOnChange } from '../view/elements/computer-change.ts'
import { el } from '../view/elements/el.ts'
import { onShow } from '../view/elements/on-show.ts'
import type { Refused } from '../view/screen/screen.ts'
import { createSurface } from '../view/surface/surface.ts'
import { computersModel } from './computers/computers-model.ts'
import { createCredentials } from './credentials/credentials.ts'
import { createAnnouncer } from './controls/announcer.ts'
import { createLeftOver } from './left-over/left-over.ts'
import { createLogs } from './logs/logs.ts'
import type { LogsSource } from './logs/logs-model.ts'
import { createComputers } from './computers/computers.ts'
import { createRemovedQuestions } from './computers/removed-questions.ts'
import { needsYouModel } from './needs-you/needs-you-model.ts'
import { createNeedsYou } from './needs-you/needs-you.ts'
import { createNewComputer } from './new-computer/new-computer.ts'
import { createStartOne } from './new-computer/start-one.ts'
import { isRoomOp } from './no-room/no-room-model.ts'
import { createNoRoom } from './no-room/no-room.ts'
import { createProject } from './project/project.ts'
import { createFixes } from './setup/fixes.ts'
import { createSetup } from './setup/setup.ts'
import { shownModel } from './shown-space/shown-space-model.ts'
import { createShowWish } from './shown-space/show-wish.ts'
import { createShownSpace } from './shown-space/shown-space.ts'

export function startPanel({ orca, document }: { orca: OrcaFrameApi; document: Document }): void {
  const surface = createSurface({
    kind: 'panel',
    orca,
    document,
    choose: selectSpace,
    // Control has been given. The canvas may have the focus, or the person may be typing elsewhere:
    // either way the list is announced and takes none.
    onStartRefused: (spaceId, error) => noRoom.offer({ kind: 'run', spaceId, op: 'resume' }, error, { focus: false })
  })
  // Before any part is made, so that it hears of a change before anything is redrawn.
  moveFocusOnChange(surface, {
    parts: () => [shown.part, project.element],
    stays: () => shown.quiet,
    move: () => rest()
  })
  const news = createAnnouncer()
  const wish = createShowWish(surface, { say: news.say })
  /** The person picked a computer, which ends the wait to show another. */
  const show = (spaceId: string) => {
    wish.drop()
    surface.show(spaceId)
  }
  const noRoom = createNoRoom(surface, { say: news.say, onClosed: () => rest() })
  /** Logs and credentials stand where the computers do while they are open, never both. */
  const toList = () => (logs.showing ? logs.focus() : credentials.showing ? credentials.focus() : computers.focus())
  /** Where the focus rests when what had it goes by itself: the shown name, else Setup, else the list. */
  const rest = () => (shown.named ? shown.focus() : onShow(setup.element) ? setup.focus() : toList())
  /** Some of what a computer is asked can be refused for room. */
  const onRefused: Refused = (spaceId, op, error) => isRoomOp(op) && noRoom.offer({ kind: 'run', spaceId, op }, error)
  const startOne = createStartOne(surface, {
    onStarted: (_, workspaceId) => noRoom.made('start-one', workspaceId),
    onAsk: wish.ask,
    onRefused: (workspace, error) =>
      noRoom.offer({ kind: 'start-one', workspace, again: () => startOne.ask(workspace) }, error),
    say: news.say
  })
  const credentials = createCredentials(surface, {
    say: news.say,
    unsay: news.unsay,
    onToggle: () => {
      if (credentials.showing) logs.close()
      render()
    },
    onClosed: () => rest()
  })
  const newComputer = createNewComputer(surface, {
    beside: credentials.button,
    onToggle: () => render(),
    onStarted: () => noRoom.made('form'),
    onAsk: wish.ask,
    onLeft: () => noRoom.made('form'),
    onClosed: () => setup.focus(),
    onRefused: (error) => noRoom.offer({ kind: 'form' }, error, { form: newComputer.element }),
    say: news.say,
    unsay: news.unsay
  })
  const setup = createSetup(surface, { say: news.say, onGone: rest })
  const fixes = createFixes(surface, { say: news.say, onGone: toList })
  const logs = createLogs(surface, { say: news.say, onToggle: () => render(), onClosed: () => computers.focus() })
  const openLogs = (spaceId: string, source?: LogsSource) => {
    logs.open(spaceId, source)
    if (logs.showing) credentials.close()
  }
  const shown = createShownSpace(surface, { under: startOne.element, onRefused, onLogs: openLogs })
  const project = createProject(surface, { say: news.say, rest: () => rest(), onOutput: (spaceId) => openLogs(spaceId, 'output') })
  const needsYou = createNeedsYou((spaceId) => {
    show(spaceId)
    // The row has gone, and its button with it: the focus goes to what was asked for.
    if (needsYou.element.hidden) rest()
  })
  const computers = createComputers(show)
  const removed = createRemovedQuestions(surface, { rowOf: computers.rowOf, say: news.say, rest: toList })
  const leftOver = createLeftOver(surface, { onAttach: wish.ask, onGone: toList, say: news.say })
  const approval = createApproval(surface, { say: news.say, rest: () => rest(), show })

  function render(): void {
    // Showing the computer that was waited for draws everything again.
    if (wish.check()) return
    const { snapshot, lost } = surface.store
    const space = surface.space
    needsYou.update(snapshot ? needsYouModel(snapshot.spaces, space?.id ?? null) : null)
    const model = shownModel({ snapshot, lost, space, settling: surface.settling })
    shown.update(model, space)
    setup.update()
    // After Setup, which takes the focus when the section goes from under it.
    project.update(model.kind === 'space' ? space : null)
    startOne.update()
    // Before New computer, which is on show for the button beside its own.
    credentials.update(newComputer.showing)
    newComputer.update(credentials.showing)
    noRoom.update()
    logs.update()
    computers.update(snapshot && !logs.showing && !credentials.showing ? computersModel(snapshot, space) : null)
    fixes.update()
    if (credentials.showing) fixes.element.hidden = true
    removed.update()
    leftOver.update()
    // Last: it may put the focus on what the others have just drawn.
    approval.update()
  }

  // The live regions are outside what gets hidden, or their first words go unheard. The lease's come
  // first and the row's last.
  document.body.append(
    el(
      'main',
      { class: 'pk-panel' },
      ...shown.announcers,
      news.element,
      approval.element,
      needsYou.element,
      shown.element,
      setup.element,
      noRoom.element,
      project.element,
      computers.element,
      logs.element,
      credentials.element,
      leftOver.element,
      newComputer.element,
      fixes.element,
      needsYou.live
    )
  )
  surface.onChange(render)
  render()
}
