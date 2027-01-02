// The Credentials view, which stands where the computers do: its button, the list with Edit and
// Delete, what waits above it, and the form in its place. It asks for the list; the Snapshot says
// when to.

import type { Vault } from '../../../protocol.ts'
import { createConfirm } from '../../view/elements/confirm.ts'
import { el, setText } from '../../view/elements/el.ts'
import type { Surface } from '../../view/surface/surface.ts'
import { TRY_AGAIN } from '../../view/words.ts'
import { focusBack, keepingFocus, type Opened } from '../controls/focus.ts'
import { pressButton, turnOff } from '../controls/press-button.ts'
import { credentialsModel } from './credentials-model.ts'
import { createCredentialForm } from './form.ts'
import { createGrants } from './grants.ts'
import { createGroups } from './groups.ts'
import { createLeftOvers } from './left-overs.ts'
import { createCredentialList } from './list.ts'
import { UNANSWERED } from '../../view/words.ts'
import { DEVELOPMENT_LINE, LOADED_FOR_DEVELOPMENT, openerText } from './words.ts'

const NEVER_SEE = 'Agents never see passwords or keys. Programs on the computer can read test settings.'

type Host = {
  say: (text: string) => void
  unsay: (text: string) => void
  /** It opened or closed, so what stands where it does has to be drawn again. */
  onToggle: () => void
  /** It had the focus, and it is not to go back to what opened it. */
  onClosed: () => void
}

export function createCredentials(surface: Surface, { say, unsay, onToggle, onClosed }: Host) {
  let open = false
  /** New computer's form is open, which hides the button that opens this. */
  let away = false
  let opened: Opened = { opener: null, shown: null }
  /** What the list was last asked for at. */
  let seen = { rev: 0, state: 'ok' as Vault['state'], lost: false }
  const pending = new Set<string>()
  const failed = new Map<string, string>()
  /** The credential whose delete is being asked about, and its name as asked. */
  let asking: { id: string; name: string } | null = null
  /** The credential whose Edit opened the form, or null for New credential. */
  let formFrom: string | null = null

  const list = createCredentialList(surface, (refused) => {
    if (refused) say(refused)
    update()
  })
  const button = pressButton(openerText(0), { class: 'pk-button pk-credentials-open', target: () => 'credentials', run: show })
  const heading = el('h2', { class: 'pk-part-heading', id: 'pk-credentials-title', tabIndex: -1 }, 'Credentials')
  const note = el('p', { class: 'pk-muted pk-credentials-note' })
  const refused = el('p', { class: 'pk-error pk-refused' })
  const retry = pressButton(TRY_AGAIN, { target: () => 'retry', run: () => void list.ask() })
  const confirm = createConfirm()
  const groups = createGroups({ edit, remove: ask })
  const add = pressButton('New credential', { target: () => 'new', run: () => edit(null) })
  const close = pressButton('Close', { target: () => 'close', run: () => shut(true) })
  const above = { say, rest: () => void (open && rest()), changed: () => update() }
  const grants = createGrants(surface, above)
  const leftOvers = createLeftOvers(surface, { ...above, heading, onAsk: () => confirm.cancel() })
  const listPart = el('div', { class: 'pk-credentials-list' }, leftOvers.element, grants.element, note, refused, retry, groups.element, el('div', { class: 'pk-actions' }, add, close))
  const form = createCredentialForm(surface, {
    say,
    unsay,
    list: () => list.now(),
    stale: () => void (open && list.ask()),
    saved(name) {
      update()
      void list.ask()
      rest()
      say(`${name} saved`)
    },
    left() {
      update()
      const back = formFrom === null ? add : groups.get(formFrom)?.edit
      if (back) back.focus()
      else heading.focus()
    }
  })
  const element = el(
    'section',
    { class: 'pk-part pk-credentials', 'aria-labelledby': heading.id, hidden: true },
    heading,
    el('p', { class: 'pk-muted' }, NEVER_SEE),
    LOADED_FOR_DEVELOPMENT && el('p', { class: 'pk-muted' }, DEVELOPMENT_LINE),
    listPart,
    form.element
  )

  /** The heading takes a focus that nothing has. One that went elsewhere meanwhile, another frame too, stays. */
  function rest(): void {
    const { activeElement, body } = surface.document
    if (activeElement === body && surface.document.hasFocus()) heading.focus()
  }

  function show(): void {
    const vault = surface.store.snapshot?.vault
    if (surface.store.lost || !vault) return
    // It has nothing to do with the computer on show.
    opened = { opener: button, shown: null, ofNoComputer: true }
    open = true
    seen = { rev: vault.rev, state: vault.state, lost: false }
    update()
    onToggle()
    heading.focus()
    void list.ask()
  }

  /** `pressed`: the person closed it, with Close. */
  function shut(pressed = false): void {
    if (!open) return
    const inside = element.contains(surface.document.activeElement)
    open = false
    confirm.cancel()
    leftOvers.reset()
    grants.reset()
    form.close()
    list.clear()
    failed.clear()
    update()
    onToggle()
    if (!inside) return
    if (!focusBack(opened, { pressed, shown: surface.space?.id ?? null, body: surface.document.body })) onClosed()
  }

  function edit(id: string | null): void {
    if (surface.store.lost) return
    const saved = id === null ? null : (list.credentials?.find((credential) => credential.id === id) ?? null)
    if (id !== null && !saved) return
    confirm.cancel()
    leftOvers.cancel()
    formFrom = id
    listPart.hidden = true
    form.open(saved)
    // The state of the store may have Save off from the first.
    update()
  }

  function ask(id: string): void {
    const row = groups.get(id)
    const name = list.credentials?.find((credential) => credential.id === id)?.name
    if (!row || name === undefined) return
    failed.delete(id)
    leftOvers.cancel()
    row.element.append(confirm.element)
    confirm.ask(
      {
        question: `Delete ${name}? Agents can't use it any more.`,
        yes: 'Delete',
        opener: row.remove,
        onAnswer(yes) {
          asking = null
          if (yes) void drop(id, name)
        }
      },
      () => heading.focus()
    )
    // Set afterwards: asking first answers any question still open, which clears this.
    asking = { id, name }
    update()
  }

  async function drop(id: string, name: string): Promise<void> {
    pending.add(id)
    update()
    const answer = await surface.request('credential.delete', { id }).catch(() => null)
    pending.delete(id)
    if (answer?.ok) {
      list.forget(id)
      say(`${name} deleted`)
      if (!open) return
      update()
      rest()
    } else {
      const why = answer ? answer.error.message : UNANSWERED
      say(why)
      if (!open) return
      failed.set(id, why)
      update()
      if (answer) return
    }
    void list.ask()
  }

  function draw(): void {
    const { snapshot, lost } = surface.store
    listPart.hidden = form.showing
    leftOvers.update()
    grants.update()
    const model = credentialsModel({
      state: snapshot!.vault!.state,
      list: list.credentials,
      refused: list.refused,
      focused: snapshot!.focused,
      lost,
      pending,
      failed,
      locale: surface.locale,
      now: Date.now()
    })
    // A question about a credential that went or was renamed, or asked before contact was lost, is withdrawn.
    if (asking && (lost || !model.groups.some((group) => group.rows.some((row) => row.id === asking!.id && row.name === asking!.name)))) {
      confirm.cancel()
    }
    note.hidden = !model.note
    setText(note, model.note ?? '')
    refused.hidden = !model.refused
    setText(refused, model.refused ?? '')
    retry.hidden = !model.retry
    turnOff(retry, model.retry?.disabled ?? false)
    groups.update(model.groups)
    add.hidden = !model.add
    turnOff(add, model.add?.disabled ?? false)
    form.update(list.credentials, snapshot!.vault!.state)
  }

  /** `computerForm`: whether New computer's form is open; as before when not given. */
  function update(computerForm = away): void {
    away = computerForm
    const { snapshot, lost } = surface.store
    const vault = snapshot?.vault ?? null
    if (open && !vault) return shut()
    button.hidden = !vault || open || away
    setText(button, openerText(leftOvers.count()))
    turnOff(button, lost)
    element.hidden = !open
    if (!open) return
    const due = !lost && (seen.lost || vault!.rev !== seen.rev || (seen.state !== 'ok' && vault!.state === 'ok'))
    seen = { rev: vault!.rev, state: vault!.state, lost }
    if (due) void list.ask()
    keepingFocus(element, heading, draw)
  }

  return {
    /** Opens the view; it is placed beside New computer. */
    button,
    element,
    update,
    get showing(): boolean {
      return open
    },
    /** Puts the focus on its heading. */
    focus(): void {
      heading.focus()
    },
    /** Another view opens in its place. */
    close: () => shut()
  }
}
