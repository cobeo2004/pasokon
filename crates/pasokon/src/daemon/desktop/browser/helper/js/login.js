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
    // The page's own listeners run in between and may have turned the field into one that shows it.
    const hides = (el) => el !== fields.password || attrType(el) === 'password';
    const fillOne = (el, value) => {
      try {
        el.focus();
      } catch (e) {
        return 'not_text';
      }
      if (!setter || !setter.set) {
        return 'not_text';
      }
      if (!hides(el)) {
        return 'not_password';
      }
      if (!el.isConnected || !counts(el)) {
        return 'page_changed';
      }
      try {
        setter.set.call(el, value);
      } catch (e) {
        return 'not_text';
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
      if (!hides(el)) {
        setter.set.call(el, '');
        return 'not_password';
      }
      return el.value === value ? null : 'not_text';
    };
    // A page may send itself at the last digit. Then it is not sent a second time.
    const state = { origin: loc, form: null, last: null, code: false, sent: false };
    const sent = () => {
      state.sent = true;
    };
    for (const field of [fields.username, fields.password].concat(fields.code)) {
      if (field) {
        field.getRootNode().addEventListener('submit', sent, true);
      }
    }
    if (globalThis.navigation) {
      navigation.addEventListener('navigate', sent);
    }
    const filled = [];
    let last = null;
    if (usernameValue !== null && fields.username) {
      const problem = fillOne(fields.username, usernameValue);
      if (problem) {
        return { error: problem };
      }
      filled.push('username');
      last = fields.username;
    }
    if (passwordValue !== null && fields.password) {
      const problem = fillOne(fields.password, passwordValue);
      if (problem) {
        return { error: problem };
      }
      filled.push('password');
      last = fields.password;
    }
    if (codeValue !== null && fields.code.length > 0) {
      const digits = fields.code.length === 1 ? [codeValue] : Array.from(codeValue);
      for (let i = 0; i < fields.code.length; i++) {
        const problem = fillOne(fields.code[i], i < digits.length ? digits[i] : '');
        if (problem) {
          return { error: problem };
        }
        last = fields.code[i];
      }
      state.code = true;
      filled.push('code');
    }
    if (filled.length === 0) {
      return { error: 'no_login' };
    }
    state.form = last.form || null;
    state.last = last;
    globalThis.__pasokonLogin = state;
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
    const root = state.last.getRootNode();
    const ready = () => {
      if (!state.form) {
        // In a shadow root the document's own active element is the host.
        return root.activeElement === state.last ? { ready: true } : { submitted: false };
      }
      const elements = Object.getOwnPropertyDescriptor(
        HTMLFormElement.prototype, 'elements').get.call(state.form);
      const button = Array.from(elements).find((el) => vis(el)
        && ['submit', 'image'].includes(el.type) && el.tagName !== 'OBJECT');
      if (button && button.matches(':disabled')) {
        return null;
      }
      // As Enter does it: the button's own click first, then the form's checks.
      let click = null;
      const clicked = (event) => {
        click = event;
      };
      addEventListener('click', clicked, true);
      state.sent = false;
      if (button) {
        HTMLElement.prototype.click.call(button);
      } else {
        HTMLFormElement.prototype.requestSubmit.call(state.form);
      }
      removeEventListener('click', clicked, true);
      return { submitted: state.sent || (click !== null && click.defaultPrevented) };
    };
    return new Promise((resolve) => {
      const started = Date.now();
      const step = () => {
        let answer = null;
        try {
          answer = state.sent ? { submitted: true } : ready();
        } catch (e) {
          answer = { error: 'backend' };
        }
        if (answer || Date.now() - started >= 1000) {
          resolve(answer || { submitted: false });
          return;
        }
        setTimeout(step, 50);
      };
      setTimeout(step, state.code ? 200 : 0);
    });
  }
  return { error: 'backend' };
}
