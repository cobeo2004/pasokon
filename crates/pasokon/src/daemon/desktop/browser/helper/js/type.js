(selector, clear) => {
  const textTypes = [
    'text',
    'search',
    'url',
    'tel',
    'email',
    'password',
    'number',
  ];
  const canType = (node) => {
    if (node.disabled) {
      return false;
    }
    if (node.tagName === 'TEXTAREA') {
      return !node.readOnly;
    }
    if (node.tagName === 'INPUT') {
      const type = (node.type || 'text').toLowerCase();
      return textTypes.includes(type) && !node.readOnly;
    }
    return node.isContentEditable;
  };
  const clearField = (node) => {
    try {
      if (node.isContentEditable) {
        node.textContent = '';
        node.dispatchEvent(new Event('input', { bubbles: true }));
      } else if (node.tagName === 'INPUT' || node.tagName === 'TEXTAREA') {
        const proto = node.tagName === 'INPUT'
          ? HTMLInputElement.prototype
          : HTMLTextAreaElement.prototype;
        const setter = Object.getOwnPropertyDescriptor(proto, 'value');
        if (setter && setter.set) {
          setter.set.call(node, '');
        } else {
          node.value = '';
        }
        node.dispatchEvent(new Event('input', { bubbles: true }));
        node.dispatchEvent(new Event('change', { bubbles: true }));
      }
    } catch (e) {
    }
  };
  let el;
  if (selector === null) {
    el = document.activeElement;
  } else {
    try {
      el = document.querySelector(selector);
    } catch (e) {
      return { error: 'bad_selector' };
    }
    if (!el) {
      return { error: 'no_element' };
    }
    if (!canType(el)) {
      return { error: 'not_text' };
    }
    try {
      el.focus();
    } catch (e) {
    }
    if (document.activeElement !== el) {
      return { error: 'not_text' };
    }
  }
  if (clear && el && canType(el)) {
    clearField(el);
    if (document.activeElement !== el) {
      return { error: 'not_text' };
    }
  }
  return { ok: true };
}
