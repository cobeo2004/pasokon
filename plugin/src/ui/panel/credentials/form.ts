// New credential, or a saved one being edited, in the list's place. What is typed is changed by the
// person alone, and an answer to a form that was left changes nothing on show.

import type { Credential, CredentialDraft, Vault } from '../../../protocol.ts'
import { el, setText } from '../../view/elements/el.ts'
import type { Surface } from '../../view/surface/surface.ts'
import { CANCEL, UNANSWERED } from '../../view/words.ts'
import { pressButton, turnOff } from '../controls/press-button.ts'
import { stateNote } from './credentials-model.ts'
import { createFormFields } from './form-fields.ts'
import { credentialDraft, firstBad, formErrors } from './form-model.ts'
import { isThis, saveCredential, unchanged } from './save.ts'
import { createSecretFields } from './secret-field.ts'

const GONE = "That credential isn't there any more."
const CHANGED = 'This credential was changed somewhere else. Close this and open it again.'

export type FormHost = {
  say: (text: string) => void
  unsay: (text: string) => void
  /** The list as it is now, or null when it was not given. */
  list: () => Promise<readonly Credential[] | null>
  /** What is saved may have changed, so the list is to be asked for. */
  stale: () => void
  saved: (name: string) => void
  /** Cancelled. */
  left: () => void
}

export function createCredentialForm(surface: Surface, host: FormHost) {
  let open = false
  let editing: Credential | null = null
  let saving = false
  let missing = false
  /** The list shows another than the form opened over, and not through a save of ours. */
  let changed = false
  let toldChanged = false
  /** What this form's saves asked for, where it may be what the list shows. */
  let sent: CredentialDraft[] = []
  /** Why nothing can be read or saved, while the store is not ready. */
  let shut: string | null = null
  /** A save of this form was not answered. */
  let unsure = false
  /** Why the last save was not done. */
  let why = ''
  /** Counts forms that were left. */
  let turn = 0

  const secrets = createSecretFields({ document: surface.document, say: host.say })
  const fields = createFormFields(secrets, (pick) => (editing ? surface.vault.reveal(editing.id, pick) : Promise.resolve(null)))
  const heading = el('h3', { class: 'pk-part-heading', id: 'pk-credential-title' })
  const total = el('p', { class: 'pk-error pk-cred-total', hidden: true })
  const refused = el('p', { class: 'pk-error pk-refused', hidden: true })
  const save = pressButton('Save', { class: 'pk-button pk-button--primary', target: () => 'save', run: () => void submit() })
  const cancel = pressButton(CANCEL, { target: () => 'cancel', run: leave })
  const element = el(
    'form',
    { class: 'pk-credential-form', 'aria-labelledby': heading.id, hidden: true, noValidate: true },
    heading,
    fields.element,
    total,
    el('div', { class: 'pk-actions' }, save, cancel),
    refused
  )

  function showTotal(message: string | undefined): void {
    total.hidden = !message
    setText(total, message ?? '')
  }

  /** Empties every field, and shows the saved one if there is one. */
  function reset(saved: Credential | null): void {
    turn++
    editing = saved
    saving = missing = unsure = changed = toldChanged = false
    sent = []
    if (why) host.unsay(why)
    why = ''
    fields.open(saved, surface.store.snapshot?.focused ?? null)
    showTotal(undefined)
  }

  function close(): void {
    open = false
    reset(null)
    draw()
  }

  function leave(): void {
    close()
    host.left()
  }

  /** Whether the one being edited is gone, or is another than the form opened over. */
  function compare(list: readonly Credential[]): void {
    const now = list.find((credential) => credential.id === editing!.id)
    missing = !now
    changed = now !== undefined && !unchanged(now, editing!) && !sent.some((draft) => isThis(now, draft))
  }

  /** The list on show may be older than what is saved, so it is asked for as a save is about to go. */
  async function stop(): Promise<string | null> {
    if (!editing) return null
    const mine = turn
    const list = await host.list()
    if (mine !== turn) return null
    if (!list) return UNANSWERED
    compare(list)
    return missing ? GONE : changed ? CHANGED : null
  }

  async function submit(): Promise<void> {
    if (!open || saving || missing || changed || shut || surface.store.lost) return
    const form = fields.values()
    const errors = formErrors(form)
    fields.show(errors)
    showTotal(errors.total)
    why = ''
    const bad = firstBad(errors, form)
    if (bad) {
      draw()
      return fields.focus(bad)
    }
    const mine = turn
    const name = form.name.trim()
    const what = { id: editing?.id ?? null, draft: credentialDraft(form), fields: fields.changed, unsure }
    saving = true
    sent.push(what.draft)
    // Before anything is read for the draft: a saved value that is on show is taken out.
    secrets.hideAll()
    draw()
    const outcome = await saveCredential({ request: surface.request, vault: surface.vault, list: host.list, stop }, what, () => mine !== turn)
    if (outcome.kind === 'failed' && outcome.unanswered) host.stale()
    if (mine !== turn || outcome.kind === 'left') return
    saving = false
    if (outcome.kind === 'failed' && outcome.unanswered) unsure = true
    // Refused, so what the list shows is not from this save.
    else if (outcome.kind === 'failed') sent = sent.filter((draft) => draft !== what.draft)
    if (outcome.kind === 'saved') {
      close()
      return host.saved(name)
    }
    why = outcome.message
    draw()
    host.say(why)
  }

  element.addEventListener('submit', (event) => event.preventDefault())
  element.addEventListener('keydown', (event) => {
    if (event.key === 'Escape' && !event.isComposing) {
      event.preventDefault()
      event.stopPropagation()
      return leave()
    }
    const tag = (event.target as HTMLElement).tagName.toLowerCase()
    // In a textarea Enter is a new line, and a button's own Enter is its press.
    if (event.key !== 'Enter' || event.isComposing || tag === 'button' || tag === 'textarea') return
    event.preventDefault()
    if (!event.repeat) void submit()
  })

  function draw(): void {
    const { lost } = surface.store
    element.hidden = !open
    setText(heading, editing ? `Edit ${editing.name}` : 'New credential')
    fields.off(lost, saving, shut !== null)
    turnOff(save, lost || saving || missing || changed || shut !== null)
    setText(save, saving ? 'Saving…' : 'Save')
    const message = shut ?? (missing ? GONE : changed ? CHANGED : why)
    refused.hidden = !message
    setText(refused, message)
  }

  return {
    element,
    close,
    /** The id of the one being edited, or null. */
    get editing(): string | null {
      return editing?.id ?? null
    },
    get showing(): boolean {
      return open
    },
    open(saved: Credential | null): void {
      open = true
      reset(saved)
      draw()
      fields.focus('name')
    },
    /** The list as it was last given, null before that, and how the store is. */
    update(list: readonly Credential[] | null, state: Vault['state']): void {
      if (!open) return
      shut = stateNote(state)
      if (editing && list) {
        const was = missing
        compare(list)
        if (missing && !was) host.say(GONE)
        if (changed && !toldChanged) host.say(CHANGED)
        toldChanged ||= changed
      }
      draw()
    }
  }
}
