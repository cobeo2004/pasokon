(mode, origin, usernameSelector, passwordSelector, codeSelector,
 usernameValue, passwordValue, codeValue) => {
  // A field that is not to be filled stops nothing by being there twice.
  const wanted = (value) => mode !== 'fill' || value !== null;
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
    && !el.matches(':disabled') && !el.readOnly;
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
  // A sandboxed document has the address of its site, but not its origin.
  const originNow = () => {
    try {
      const shown = String(location.origin);
      return String(self.origin) === shown ? shown : 'null';
    } catch (e) {
      return '';
    }
  };
  // Boxes of one digit: six in one form, in one parent, or alone in the page.
  const sixBoxes = (all) => {
    const boxes = all.filter((el) => codeLike(el) && el.maxLength === 1);
    const sixes = (keyOf) => {
      const groups = new Map();
      for (const el of boxes) {
        groups.set(keyOf(el), (groups.get(keyOf(el)) || []).concat(el));
      }
      groups.delete(null);
      return Array.from(groups.values()).filter((list) => list.length === 6);
    };
    const inForm = sixes((el) => el.form);
    const six = inForm.length > 0 ? inForm : sixes((el) => el.parentNode);
    const loose = boxes.filter((el) => !el.form);
    return six.length === 0 && loose.length === 6 ? [loose] : six;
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
      const left = current.length > 0 ? current : list;
      if (left.length > 1 && wanted(passwordValue)) {
        return { error: 'ambiguous' };
      }
      out.password = left.length === 1 ? left[0] : null;
    }
    const six = sixBoxes(all);
    // One box found stands for the six it is one of.
    const whole = (el) => six.find((group) => group.includes(el)) || [el];
    if (codeSelector !== null) {
      const got = bySelector(codeSelector, false);
      if (got.error) {
        return got;
      }
      out.code = whole(got.el);
    } else {
      // Beside a password the code is one of the same form, or another form would be sent.
      const form = out.password && wanted(passwordValue) ? out.password.form : null;
      const capable = all.filter((el) => codeLike(el) && attrType(el) !== 'email'
        && !tokens(el).includes('username') && !tokens(el).includes('email')
        && (!form || el.form === form));
      const auto = capable.filter((el) => tokens(el).includes('one-time-code'));
      const named = capable.filter((el) => {
        const attrs = [el.getAttribute('name'), el.id,
          el.getAttribute('aria-label'), el.getAttribute('placeholder')];
        return attrs.some((v) => typeof v === 'string' && CODE_RE.test(v));
      });
      const found = [auto, named, six.flat()].find((list) => list.length > 0) || [];
      const group = found.length > 0 ? whole(found[0]) : [];
      if (found.every((el) => group.includes(el))) {
        out.code = group;
      } else if (wanted(codeValue)) {
        return { error: 'ambiguous' };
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
          if (wanted(usernameValue)) {
            return { error: 'ambiguous' };
          }
        } else if (auto.length === 1) {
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
        if (match.length > 1 && wanted(usernameValue)) {
          return { error: 'ambiguous' };
        }
        if (match.length === 1) {
          out.username = match[0];
        }
      }
    }
    return { fields: out };
  };
