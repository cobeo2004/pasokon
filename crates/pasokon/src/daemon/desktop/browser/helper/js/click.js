(selector) => {
  let el;
  try {
    el = document.querySelector(selector);
  } catch (e) {
    return { error: 'bad_selector' };
  }
  if (!el) {
    return { error: 'no_element' };
  }
  try {
    el.scrollIntoView({
      behavior: 'instant',
      block: 'center',
      inline: 'center',
    });
  } catch (e) {
    try {
      el.scrollIntoView();
    } catch (e2) {
    }
  }
  const rects = el.getClientRects();
  for (const rect of rects) {
    if (!(rect.width > 0 && rect.height > 0)) {
      continue;
    }
    const x = rect.left + rect.width / 2;
    const y = rect.top + rect.height / 2;
    const hit = document.elementFromPoint(x, y);
    if (hit && (hit === el || el.contains(hit))) {
      return { ok: true, x: x, y: y };
    }
  }
  return { error: 'covered' };
}
