(() => {
  const vis = (el) => {
    if (!el || !el.getClientRects || el.getClientRects().length === 0) {
      return false;
    }
    const r = el.getBoundingClientRect();
    if (!(r.width > 0 && r.height > 0)) {
      return false;
    }
    const s = getComputedStyle(el);
    return s.display !== 'none' && s.visibility !== 'hidden'
      && s.visibility !== 'collapse'
      && parseFloat(s.opacity || '1') !== 0;
  };
  const safe = (v) => {
    try {
      return String(v);
    } catch (e) {
      return '';
    }
  };
  const isPassword = (el) => {
    if (el.tagName === 'INPUT' && el.type === 'password') {
      return true;
    }
    const auto = (el.getAttribute('autocomplete') || '').toLowerCase();
    const tokens = auto.split(/\s+/);
    return tokens.includes('current-password') || tokens.includes('new-password');
  };
  const roleOf = (el) => {
    if (isPassword(el)) {
      return 'password';
    }
    const attr = el.getAttribute('role');
    if (attr && attr.trim()) {
      return attr.trim().split(/\s+/)[0];
    }
    if (el.tagName === 'A') {
      return 'link';
    }
    if (el.tagName === 'BUTTON') {
      return 'button';
    }
    if (el.tagName === 'TEXTAREA') {
      return 'textbox';
    }
    if (el.tagName === 'SELECT') {
      return el.multiple ? 'listbox' : 'combobox';
    }
    if (el.tagName === 'INPUT') {
      const t = (el.type || 'text').toLowerCase();
      if (t === 'password') {
        return 'password';
      }
      if (t === 'checkbox') {
        return 'checkbox';
      }
      if (t === 'radio') {
        return 'radio';
      }
      if (t === 'range') {
        return 'slider';
      }
      if (['submit', 'button', 'reset', 'image'].includes(t)) {
        return 'button';
      }
      return 'textbox';
    }
    if (el.isContentEditable || el.hasAttribute('contenteditable')) {
      return 'textbox';
    }
    return 'generic';
  };
  const nameOf = (el) => {
    const aria = el.getAttribute('aria-label');
    if (aria && aria.trim()) {
      return aria.trim();
    }
    const by = el.getAttribute('aria-labelledby');
    if (by) {
      const txt = by.split(/\s+/).map((id) => {
        const n = document.getElementById(id);
        return n ? (n.innerText || n.textContent || '') : '';
      }).join(' ').trim();
      if (txt) {
        return txt.replace(/\s+/g, ' ');
      }
    }
    if (el.labels && el.labels.length) {
      const txt = Array.from(el.labels)
        .map((l) => l.innerText || l.textContent || '')
        .join(' ').trim();
      if (txt) {
        return txt.replace(/\s+/g, ' ');
      }
    }
    if (el.tagName === 'INPUT'
        && ['button', 'submit', 'reset'].includes((el.type || '').toLowerCase())) {
      const v = safe(el.value).trim();
      if (v) {
        return v;
      }
    }
    const text = safe(el.innerText || el.textContent || '').trim();
    if (text) {
      return text.replace(/\s+/g, ' ');
    }
    const ph = el.getAttribute('placeholder');
    return ph && ph.trim() ? ph.trim() : '';
  };
  const valueOf = (el) => {
    if (isPassword(el)) {
      return null;
    }
    if (el.tagName === 'INPUT' || el.tagName === 'TEXTAREA' || el.tagName === 'SELECT') {
      return safe(el.value);
    }
    if (el.isContentEditable || el.hasAttribute('contenteditable')) {
      return safe(el.innerText || el.textContent || '');
    }
    return null;
  };
  const idUnique = (node) => {
    try {
      return document.querySelectorAll('#' + CSS.escape(node.id)).length === 1;
    } catch (e) {
      return false;
    }
  };
  const selectorOf = (el) => {
    const unique = (s) => {
      try {
        const list = document.querySelectorAll(s);
        return list.length === 1 && list[0] === el;
      } catch (e) {
        return false;
      }
    };
    if (el.id) {
      const s = '#' + CSS.escape(el.id);
      if (unique(s)) {
        return s;
      }
    }
    const parts = [];
    let cur = el;
    while (cur && cur.nodeType === 1 && cur !== document.documentElement) {
      if (cur !== el && cur.id && idUnique(cur)) {
        parts.unshift('#' + CSS.escape(cur.id));
        return parts.join(' > ');
      }
      let part = cur.tagName.toLowerCase();
      const parent = cur.parentElement;
      if (parent) {
        const same = Array.from(parent.children)
          .filter((c) => c.tagName === cur.tagName);
        if (same.length > 1) {
          part += ':nth-of-type(' + (same.indexOf(cur) + 1) + ')';
        }
      }
      parts.unshift(part);
      cur = parent;
    }
    if (cur === document.documentElement) {
      parts.unshift('html');
    }
    return parts.join(' > ');
  };
  let text = (document.body
    ? document.body.innerText
    : (document.documentElement ? document.documentElement.innerText : '')) || '';
  let truncated = false;
  const chars = Array.from(text);
  if (chars.length > 32768) {
    text = chars.slice(0, 32768).join('');
    truncated = true;
  }
  const elements = [];
  const nodes = document.querySelectorAll(
    'a, button, input, textarea, select, [role], [contenteditable]'
  );
  for (const el of nodes) {
    if (!vis(el)) {
      continue;
    }
    if (elements.length >= 200) {
      truncated = true;
      break;
    }
    const r = el.getBoundingClientRect();
    elements.push({
      selector: selectorOf(el),
      role: roleOf(el),
      name: nameOf(el),
      value: valueOf(el),
      x: r.left,
      y: r.top,
      width: r.width,
      height: r.height,
    });
  }
  return {
    url: location.href,
    title: document.title,
    loading: document.readyState !== 'complete',
    text: text,
    elements: elements,
    truncated: truncated,
  };
})()
