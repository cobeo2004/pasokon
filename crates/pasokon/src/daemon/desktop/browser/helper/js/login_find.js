(mode, origin, usernameSelector, passwordSelector, codeSelector,
 usernameValue, passwordValue, codeValue) => {
  const CODE_RE = /otp|one.?time|2fa|mfa|totp|authenticat|verification|security.?code/i;
  const USER_RE = /user|login|e-?mail|account/i;
  const TEXT_TYPES = ['text', 'email', 'tel'];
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
  const attrType = (el) => {
    const raw = el.getAttribute('type');
    return raw === null || raw === '' ? 'text' : raw.toLowerCase();
  };
  const tokens = (el) => (el.getAttribute('autocomplete') || '')
    .toLowerCase().split(/\s+/).filter(Boolean);
  const textLike = (el) => TEXT_TYPES.includes(attrType(el));
  const codeLike = (el) => textLike(el) || attrType(el) === 'number';
  const counts = (el) => el.tagName === 'INPUT' && vis(el)
    && !el.disabled && !el.readOnly;
  const collect = (root, out) => {
    let nodes;
    try {
      nodes = root.querySelectorAll('*');
    } catch (e) {
      return;
    }
    for (const el of nodes) {
      if (counts(el)) {
        out.push(el);
      }
      if (el.shadowRoot) {
        collect(el.shadowRoot, out);
      }
    }
  };
  const collectInputs = () => {
    const out = [];
    collect(document, out);
    return out;
  };
  const roots = () => {
    const out = [document];
    const walk = (root) => {
      let nodes;
      try {
        nodes = root.querySelectorAll('*');
      } catch (e) {
        return;
      }
      for (const el of nodes) {
        if (el.shadowRoot) {
          out.push(el.shadowRoot);
          walk(el.shadowRoot);
        }
      }
    };
    walk(document);
    return out;
  };
  const query = (sel) => {
    for (const root of roots()) {
      let found;
      try {
        found = root.querySelector(sel);
      } catch (e) {
        return { error: 'bad_selector' };
      }
      if (found) {
        return { el: found };
      }
    }
    return { el: null };
  };
  const bySelector = (sel, password) => {
    const found = query(sel);
    if (found.error) {
      return found;
    }
    if (!found.el) {
      return { error: 'no_element' };
    }
    const el = found.el;
    if (password && (el.tagName !== 'INPUT' || attrType(el) !== 'password')) {
      return { error: 'not_password' };
    }
    if (!counts(el)) {
      return { error: 'no_element' };
    }
    return { el: el };
  };
  const originNow = () => {
    try {
      return String(location.origin);
    } catch (e) {
      return '';
    }
  };
  const findFields = () => {
    const all = collectInputs();
    const out = { password: null, username: null, code: [] };
    if (passwordSelector !== null) {
      const got = bySelector(passwordSelector, true);
      if (got.error) {
        return got;
      }
      out.password = got.el;
    } else {
      const list = all.filter((el) => attrType(el) === 'password'
        && !tokens(el).includes('new-password'));
      const current = list.filter((el) => tokens(el).includes('current-password'));
      if (current.length > 1) {
        return { error: 'ambiguous' };
      }
      if (current.length === 1) {
        out.password = current[0];
      } else if (list.length > 1) {
        return { error: 'ambiguous' };
      } else if (list.length === 1) {
        out.password = list[0];
      }
    }
    if (codeSelector !== null) {
      const got = bySelector(codeSelector, false);
      if (got.error) {
        return got;
      }
      out.code = [got.el];
    } else {
      const capable = all.filter(codeLike);
      const groups = new Map();
      for (const el of capable) {
        if (el.maxLength === 1) {
          const key = el.form || el.parentElement;
          if (key) {
            if (!groups.has(key)) {
              groups.set(key, []);
            }
            groups.get(key).push(el);
          }
        }
      }
      const six = [];
      for (const list of groups.values()) {
        if (list.length === 6) {
          six.push(list);
        }
      }
      const inSix = (list) => six.some((group) => list.length === 6
        && list.every((el) => group.indexOf(el) >= 0));
      const auto = capable.filter((el) => tokens(el).includes('one-time-code'));
      if (auto.length === 1) {
        out.code = [auto[0]];
      } else if (auto.length > 1 && inSix(auto)) {
        out.code = auto;
      } else if (auto.length > 1) {
        return { error: 'ambiguous' };
      } else {
        const named = capable.filter((el) => {
          const attrs = [el.getAttribute('name'), el.id,
            el.getAttribute('aria-label'), el.getAttribute('placeholder')];
          return attrs.some((v) => typeof v === 'string' && CODE_RE.test(v));
        });
        if (named.length === 1) {
          out.code = [named[0]];
        } else if (named.length > 1 && inSix(named)) {
          out.code = named;
        } else if (named.length > 1) {
          return { error: 'ambiguous' };
        } else if (six.length > 1) {
          return { error: 'ambiguous' };
        } else if (six.length === 1) {
          out.code = six[0];
        }
      }
    }
    const codeSet = new Set(out.code);
    if (usernameSelector !== null) {
      const got = bySelector(usernameSelector, false);
      if (got.error) {
        return got;
      }
      out.username = got.el;
    } else {
      const names = all.filter((el) => textLike(el) && !codeSet.has(el));
      if (out.password) {
        const form = out.password.form;
        const scope = form ? names.filter((el) => el.form === form) : names;
        const auto = scope.filter((el) => {
          const t = tokens(el);
          return t.includes('username') || t.includes('email');
        });
        if (auto.length > 1) {
          return { error: 'ambiguous' };
        }
        if (auto.length === 1) {
          out.username = auto[0];
        } else {
          const at = all.indexOf(out.password);
          let last = null;
          for (const el of scope) {
            if (all.indexOf(el) < at) {
              last = el;
            }
          }
          out.username = last;
        }
      } else {
        const match = names.filter((el) => {
          const t = tokens(el);
          if (t.includes('username') || t.includes('email')) {
            return true;
          }
          if (attrType(el) === 'email') {
            return true;
          }
          const attrs = [el.getAttribute('name'), el.id,
            el.getAttribute('autocomplete')];
          return attrs.some((v) => typeof v === 'string' && USER_RE.test(v));
        });
        if (match.length > 1) {
          return { error: 'ambiguous' };
        }
        if (match.length === 1) {
          out.username = match[0];
        }
      }
    }
    return { fields: out };
  };
