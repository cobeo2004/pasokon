  if (mode === 'look') {
    const loc = originNow();
    if (!loc || loc === 'null') {
      return { error: 'no_login' };
    }
    const found = findFields();
    if (found.error) {
      return found;
    }
    const username = found.fields.username !== null;
    const password = found.fields.password !== null;
    const code = found.fields.code.length > 0;
    if (!username && !password && !code) {
      return { error: 'no_login' };
    }
    return {
      origin: loc,
      username: username,
      password: password,
      code: code,
    };
  }
  if (mode === 'fill') {
    const loc = originNow();
    if (loc !== origin) {
      return { error: 'other_origin' };
    }
    if (!loc || loc === 'null') {
      return { error: 'no_login' };
    }
    const found = findFields();
    if (found.error) {
      return found;
    }
    const fields = found.fields;
    const setter = Object.getOwnPropertyDescriptor(
      HTMLInputElement.prototype, 'value');
    const fillOne = (el, value) => {
      try {
        el.focus();
      } catch (e) {
        return false;
      }
      if (!setter || !setter.set) {
        return false;
      }
      try {
        setter.set.call(el, value);
      } catch (e) {
        return false;
      }
      try {
        el.dispatchEvent(new InputEvent('input', {
          bubbles: true,
          inputType: 'insertText',
          data: value,
        }));
        el.dispatchEvent(new Event('change', { bubbles: true }));
      } catch (e) {
      }
      return el.value === value;
    };
    const filled = [];
    let last = null;
    if (usernameValue !== null && fields.username) {
      if (!fillOne(fields.username, usernameValue)) {
        return { error: 'not_text' };
      }
      filled.push('username');
      last = fields.username;
    }
    if (passwordValue !== null && fields.password) {
      if (!fillOne(fields.password, passwordValue)) {
        return { error: 'not_text' };
      }
      filled.push('password');
      last = fields.password;
    }
    if (codeValue !== null && fields.code.length > 0) {
      if (fields.code.length === 1) {
        if (!fillOne(fields.code[0], codeValue)) {
          return { error: 'not_text' };
        }
        last = fields.code[0];
      } else {
        const chars = Array.from(codeValue);
        for (let i = 0; i < fields.code.length; i++) {
          const digit = i < chars.length ? chars[i] : '';
          if (!fillOne(fields.code[i], digit)) {
            return { error: 'not_text' };
          }
          last = fields.code[i];
        }
      }
      filled.push('code');
    }
    if (filled.length === 0) {
      return { error: 'no_login' };
    }
    globalThis.__pasokonLogin = {
      origin: loc,
      form: last.form || null,
      last: last,
    };
    return { filled: filled };
  }
  if (mode === 'submit') {
    const state = globalThis.__pasokonLogin;
    if (!state) {
      return { error: 'page_changed' };
    }
    const loc = originNow();
    if (loc !== origin) {
      return { error: 'other_origin' };
    }
    if (!state.form) {
      if (document.activeElement !== state.last) {
        return { submitted: false };
      }
      return { ready: true };
    }
    const form = state.form;
    return new Promise((resolve) => {
      const started = Date.now();
      const step = () => {
        let button = null;
        try {
          for (const el of form.elements) {
            const tag = el.tagName;
            const raw = (el.getAttribute('type') || '').toLowerCase();
            const submit = (tag === 'INPUT' && raw === 'submit')
              || (tag === 'BUTTON' && (raw === 'submit' || raw === ''));
            if (submit && vis(el)) {
              button = el;
              break;
            }
          }
        } catch (e) {
          resolve({ error: 'backend' });
          return;
        }
        if (!button) {
          try {
            form.requestSubmit();
          } catch (e) {
            resolve({ error: 'backend' });
            return;
          }
          resolve({ submitted: true });
          return;
        }
        if (!button.disabled) {
          try {
            form.requestSubmit(button);
          } catch (e) {
            resolve({ error: 'backend' });
            return;
          }
          resolve({ submitted: true });
          return;
        }
        if (Date.now() - started >= 1000) {
          resolve({ submitted: false });
          return;
        }
        setTimeout(step, 50);
      };
      step();
    });
  }
  return { error: 'backend' };
}
