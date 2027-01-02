// A name cut with … is cut at a whole letter, which leaves a blank after it, up to a letter wide.
// This draws the name's box in to the …, so what follows stays against it.

/** Call when the name or the room for it changes. */
export function trimToFit(name: HTMLElement): void {
  name.style.width = ''
  const text = name.firstChild
  if (!text || name.scrollWidth <= name.clientWidth) return
  const room = name.getBoundingClientRect().width

  const style = getComputedStyle(name)
  const measure = name.ownerDocument.createElement('canvas').getContext('2d')!
  measure.font = `${style.fontWeight} ${style.fontSize} ${style.fontFamily}`
  const more = measure.measureText('…').width

  const range = name.ownerDocument.createRange()
  range.setStart(text, 0)
  let fits = 0
  let end = 0
  for (const letter of text.textContent!) {
    range.setEnd(text, (end += letter.length))
    const width = range.getBoundingClientRect().width + more
    if (width > room) break
    fits = width
  }
  // Rounded up a little, or the letter that only just fits would be cut as well.
  if (fits > 0) name.style.width = `${Math.min(room, fits + 0.5)}px`
}
