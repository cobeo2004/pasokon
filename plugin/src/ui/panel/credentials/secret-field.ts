// The one field every secret is typed into: Show, Hide and when it hides by itself. The secret is only
// ever its input's `value`; nothing here keeps it.

import { timerOn } from '../../view/elements/timer.ts'
import type { Secret } from './form-model.ts'
import { createSecretParts } from './secret-parts.ts'

const HIDES_AFTER_MS = 30_000
const CANT_READ = "Couldn't read it. Try again."
const ONE_LINE = 'Values can have only one line.'

export type SecretHost = { document: Document; say: (text: string) => void }

export type SecretOptions = {
  id: string
  label: string
  /** How Show, Hide and what is said name it: `password`, or `value of API_URL`. */
  what: () => string
  hint?: string
  /** Reads the saved value, or null. */
  reveal: () => Promise<string | null>
  /** The saved one can be taken away. */
  removable?: boolean
  /** The text as it is stored. */
  stored?: (text: string) => string
  /** The person typed, pasted, removed or brought back. */
  onEdit?: () => void
}

export type SecretField = ReturnType<ReturnType<typeof createSecretFields>['field']>

const capital = (text: string) => text.charAt(0).toUpperCase() + text.slice(1)

/** The secret fields of one page: one shows at a time, and all hide when the page is not looked at. */
export function createSecretFields({ document, say }: SecretHost) {
  const fields = new Set<{ hide(quiet?: boolean): void }>()
  const timer = timerOn(document.defaultView!)
  const hideAll = () => {
    for (const field of fields) field.hide()
  }
  document.addEventListener('visibilitychange', () => document.visibilityState === 'hidden' && hideAll())
  document.defaultView!.addEventListener('pagehide', hideAll)
  document.defaultView!.addEventListener('blur', hideAll)

  function field(options: SecretOptions) {
    const stored = options.stored ?? ((text: string) => text)
    let status: 'hidden' | 'showing' | 'shown' = 'hidden'
    /** A saved one stays unless something is typed. */
    let saved = false
    /** The input holds the saved value as it was read. */
    let fetched = false
    let removing = false
    let lost = false
    let busy = false
    /** The store gives no saved value for now. */
    let shut = false
    /** What the field itself could not do, and what the form found wrong. */
    let own = ''
    let found = ''
    /** Counts hides and edits, so an answer to Show that is late is thrown away. */
    let turn = 0
    let stop: (() => void) | null = null

    const parts = createSecretParts(document, options, {
      eye: () => void (status === 'shown' ? hide() : show()),
      remove: () => (removing ? keep() : takeAway()),
      edited,
      refused() {
        own = ONE_LINE
        say(ONE_LINE)
        render()
      }
    })

    const render = () => parts.draw({ name: options.what(), status, saved, removing, lost, busy, shut, problem: own || found })

    function disarm(): void {
      stop?.()
      stop = null
    }

    function arm(): void {
      disarm()
      stop = timer(() => hide(), HIDES_AFTER_MS)
    }

    function unmask(): void {
      status = 'shown'
      say(`${capital(options.what())} shown`)
      render()
    }

    async function show(): Promise<void> {
      for (const other of fields) if (other !== self) other.hide(true)
      own = ''
      arm()
      if (parts.input.value !== '') return unmask()
      const mine = ++turn
      status = 'showing'
      render()
      const value = await options.reveal().catch(() => null)
      if (mine !== turn) return
      if (value === null) {
        disarm()
        status = 'hidden'
        own = CANT_READ
        say(CANT_READ)
        return render()
      }
      parts.input.value = value
      fetched = true
      unmask()
    }

    /** Takes out what it holds. Chrome’s Undo does not give back what a script put in and took out. */
    function forget(): void {
      parts.input.value = ''
      fetched = false
    }

    /** Masks it; a saved value that is unchanged is taken out. */
    function hide(quiet = false): void {
      turn++
      disarm()
      if (status === 'hidden') return
      const was = status
      status = 'hidden'
      if (fetched) forget()
      if (was === 'shown' && !quiet) say(`${capital(options.what())} hidden`)
      render()
    }

    function edited(): void {
      fetched = false
      own = ''
      if (status === 'showing') hide()
      // Emptied, a saved one is back to Saved, masked.
      else if (status === 'shown' && parts.input.value === '' && saved) {
        status = 'hidden'
        disarm()
      } else if (status === 'shown') arm()
      render()
      options.onEdit?.()
    }

    /** Empties it, forgetting what was fetched or typed. */
    function empty(): void {
      turn++
      disarm()
      status = 'hidden'
      own = ''
      fetched = false
      parts.renew()
    }

    function takeAway(): void {
      removing = true
      empty()
      render()
      options.onEdit?.()
    }

    function keep(): void {
      removing = false
      render()
      options.onEdit?.()
    }

    const self = {
      element: parts.element,
      focus(): void {
        parts.input.focus()
      },
      /** What the form's model is told: never the value. */
      state(): Secret {
        const text = self.typed()
        const bytes = text === '' ? 0 : new TextEncoder().encode(JSON.stringify(text)).length
        return { has: text !== '', bytes, saved: saved && !removing }
      },
      /** What is new and would be saved; empty when nothing is. */
      typed(): string {
        return fetched || removing ? '' : stored(parts.input.value)
      },
      /** The saved one is to be taken away. */
      get removed(): boolean {
        return removing
      },
      /** As a form opens or is left: empty, and Saved if there is a saved one. */
      open(has: boolean): void {
        saved = has
        removing = false
        found = ''
        empty()
        render()
      },
      /** A renamed setting has no saved value: a fetched one goes, a typed one stays. */
      setSaved(has: boolean): void {
        if (has !== saved) {
          saved = has
          removing = false
          if (!has && (fetched || status === 'showing')) empty()
        }
        render()
      },
      hide,
      wrong(message: string | undefined): void {
        found = message ?? ''
        render()
      },
      /** Without contact, while the form is being saved, or while the store gives no saved value. */
      off(noContact: boolean, saving: boolean, noStore: boolean): void {
        const now = (noContact && !lost) || (saving && !busy) || (noStore && !shut)
        lost = noContact
        busy = saving
        shut = noStore
        if (now) hide()
        render()
      },
      /** For a row that is taken out of the form. */
      dispose(): void {
        empty()
        fields.delete(self)
      }
    }
    fields.add(self)
    render()
    return self
  }

  return { field, hideAll }
}
