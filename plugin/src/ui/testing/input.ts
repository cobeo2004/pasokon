import type { InputEvent, Modifier } from '../../protocol.ts'

export const move = (x: number, mods: Modifier[] = []): InputEvent => ({ kind: 'move', x, y: x, mods })

export const press = (down: boolean, x = 0.5, button: 'left' | 'middle' | 'right' = 'left'): InputEvent => ({
  kind: 'button',
  button,
  down,
  x,
  y: x,
  mods: []
})

export const click = (x = 0.5): InputEvent[] => [press(true, x), press(false, x)]

export const scroll = (dy: number, mods: Modifier[] = []): InputEvent => ({
  kind: 'scroll',
  x: 0.5,
  y: 0.5,
  dx: 0,
  dy,
  mods
})

export const key = (code: string, down: boolean): InputEvent => ({
  kind: 'key',
  key: code,
  code,
  down,
  repeat: false,
  mods: []
})
