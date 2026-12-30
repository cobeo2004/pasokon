// Where the picture is inside the canvas, and where a pointer is on the picture. The canvas uses
// `object-fit: contain`. Everything is in CSS pixels in and fractions out, so device pixel ratio
// and Orca's zoom cancel.

export type Size = { width: number; height: number }
export type Rect = Size & { left: number; top: number }

/** The part of `box` the picture is drawn in. */
export function drawnRect(box: Rect, frame: Size): Rect {
  const scale = frame.width > 0 && frame.height > 0 ? Math.min(box.width / frame.width, box.height / frame.height) : 0
  const width = frame.width * scale
  const height = frame.height * scale
  return { left: box.left + (box.width - width) / 2, top: box.top + (box.height - height) / 2, width, height }
}

const clamp = (value: number) => Math.min(1, Math.max(0, value))

/** The pointer as fractions of the picture, limited to 0 to 1 so a drag can leave it. */
export function toPoint(clientX: number, clientY: number, rect: Rect): { x: number; y: number } {
  if (rect.width <= 0 || rect.height <= 0) return { x: 0, y: 0 }
  return { x: clamp((clientX - rect.left) / rect.width), y: clamp((clientY - rect.top) / rect.height) }
}

/** False in the letterbox: a press that starts there is ignored. */
export function inside(clientX: number, clientY: number, rect: Rect): boolean {
  if (rect.width <= 0 || rect.height <= 0) return false
  return (
    clientX >= rect.left &&
    clientX <= rect.left + rect.width &&
    clientY >= rect.top &&
    clientY <= rect.top + rect.height
  )
}
