// When the computer on show changes, a focus on anything that was the old one's does not stay on a
// control: a space or Enter there would act on the new one, and what follows could reach it. Each
// page puts it on the new one's name, where a key does nothing.

import { onShow } from './on-show.ts'

/**
 * Call before any part of the page listens to the surface. It has to hear of a change before the
 * strip or a menu redraws, which can take the focus off what goes.
 */
export function moveFocusOnChange(
  surface: {
    readonly space: { id: string } | null
    document: Document
    onChange(listener: () => void): unknown
  },
  {
    parts,
    stays,
    move
  }: {
    /** What belongs to the computer on show. */
    parts: () => Element[]
    /** Where in them a key does nothing, so the focus may stay while it is on show. */
    stays: () => HTMLElement[]
    /** Puts the focus on the new computer's name, or where the page wants it with none. */
    move: () => void
  }
): void {
  let shownId: string | null = null
  /** Whether the focus was on the old one's part; null while no change waits to be placed. */
  let onOld: boolean | null = null
  const inside = () => parts().some((part) => part.contains(surface.document.activeElement))

  /** A redraw, or what closes during it, may also have put the focus on a control of the new one. */
  function place(): void {
    const was = onOld
    onOld = null
    const at = surface.document.activeElement
    if ((was || inside()) && !stays().some((quiet) => quiet === at && onShow(quiet))) move()
  }

  surface.onChange(() => {
    const id = surface.space?.id ?? null
    if (id === shownId) return
    shownId = id
    // Once all of it is drawn, the page's parts and what they do as they close included.
    if (onOld === null) queueMicrotask(place)
    onOld ||= inside()
  })
}
