// A window's timer as the parts take one: setting it answers what cancels it.

export const timerOn = (view: Window) => (run: () => void, ms: number) => {
  const timer = view.setTimeout(run, ms)
  return () => view.clearTimeout(timer)
}
