(() => {
  if (window.__supergravity_browser) return;

  const MAX_CONSOLE = 200;
  const consoleBuffer = [];
  const uidToElement = new Map();
  let nextUid = 1;

  function formatArg(arg) {
    if (typeof arg === 'string') return arg;
    if (arg instanceof Error) return arg.stack || arg.message || String(arg);
    try {
      return JSON.stringify(arg);
    } catch {
      return String(arg);
    }
  }

  function pushConsole(level, args, source, line) {
    const message = Array.from(args || [])
      .map(formatArg)
      .join(' ')
      .slice(0, 4000);
    consoleBuffer.push({
      level: String(level || 'log'),
      message,
      source: source ? String(source) : null,
      line: typeof line === 'number' ? line : null,
      timestamp: new Date().toISOString(),
    });
    if (consoleBuffer.length > MAX_CONSOLE) {
      consoleBuffer.splice(0, consoleBuffer.length - MAX_CONSOLE);
    }
  }

  for (const level of ['log', 'info', 'warn', 'error', 'debug']) {
    const orig = console[level];
    if (typeof orig === 'function') {
      console[level] = function (...args) {
        try {
          pushConsole(level, args);
        } catch {}
        return orig.apply(this, args);
      };
    }
  }

  window.addEventListener('error', (event) => {
    try {
      pushConsole(
        'error',
        [event.message || 'Uncaught error'],
        event.filename || null,
        event.lineno || null
      );
    } catch {}
  });

  window.addEventListener('unhandledrejection', (event) => {
    try {
      pushConsole('error', ['Unhandled promise rejection:', event.reason]);
    } catch {}
  });

  function isVisible(el) {
    if (!el || el.nodeType !== 1) return false;
    const style = window.getComputedStyle(el);
    if (!style || style.display === 'none' || style.visibility === 'hidden') {
      return false;
    }
    if (el.offsetWidth === 0 && el.offsetHeight === 0 && style.position !== 'fixed') {
      const rect = el.getBoundingClientRect();
      if (rect.width === 0 && rect.height === 0) return false;
    }
    return true;
  }

  function isInteractive(el) {
    const tag = el.tagName.toLowerCase();
    if (['a', 'button', 'input', 'textarea', 'select', 'summary', 'option'].includes(tag)) {
      return !(el.disabled === true);
    }
    const role = (el.getAttribute('role') || '').toLowerCase();
    if (
      [
        'button',
        'link',
        'menuitem',
        'tab',
        'checkbox',
        'radio',
        'switch',
        'textbox',
        'combobox',
        'searchbox',
      ].includes(role)
    ) {
      return true;
    }
    if (el.isContentEditable) return true;
    const tabIndex = el.getAttribute('tabindex');
    if (tabIndex !== null && tabIndex !== '-1') return true;
    if (el.hasAttribute('onclick')) return true;
    return false;
  }

  function cleanText(text, limit = 140) {
    const norm = String(text || '').replace(/\s+/g, ' ').trim();
    if (norm.length <= limit) return norm;
    return norm.slice(0, limit - 3) + '...';
  }

  function elementLabel(el) {
    const aria = el.getAttribute('aria-label');
    if (aria) return cleanText(aria);
    const placeholder = el.getAttribute('placeholder');
    const title = el.getAttribute('title');
    const alt = el.getAttribute('alt');
    const tag = el.tagName.toLowerCase();
    if (tag === 'input' || tag === 'textarea' || tag === 'select') {
      if (el.id) {
        const lbl = document.querySelector(`label[for="${CSS.escape(el.id)}"]`);
        if (lbl && lbl.textContent) return cleanText(lbl.textContent);
      }
      if (placeholder) return cleanText(placeholder);
      if (el.name) return cleanText(el.name);
      if (el.value && el.type !== 'password') return cleanText(el.value);
    }
    const txt = cleanText(el.innerText || el.textContent || '');
    if (txt) return txt;
    return cleanText(title || alt || placeholder || '');
  }

  function snapshot(selector, maxChars = 16000) {
    uidToElement.clear();
    nextUid = 1;

    const root = selector
      ? document.querySelector(selector)
      : document.body || document.documentElement;
    if (!root) {
      return {
        url: location.href,
        title: document.title || '',
        tree: selector ? `(selector not found: ${selector})` : '(empty document)',
        elementCount: 0,
        truncated: false,
      };
    }

    const lines = [];
    let totalChars = 0;
    let truncated = false;
    let elementCount = 0;

    function pushLine(line) {
      if (totalChars + line.length + 1 > maxChars) {
        truncated = true;
        return false;
      }
      lines.push(line);
      totalChars += line.length + 1;
      return true;
    }

    function walk(node, depth) {
      if (truncated || !node) return;
      if (node.nodeType === 3) {
        const t = cleanText(node.nodeValue || '', 240);
        if (t && depth > 0) {
          // Only emit standalone text nodes if parent wasn't already emitted as an interactive/heading line
          const p = node.parentElement;
          if (p && !isInteractive(p) && !/^H[1-6]$/.test(p.tagName)) {
            pushLine(`${'  '.repeat(Math.min(depth, 6))}${t}`);
          }
        }
        return;
      }
      if (node.nodeType !== 1) return;
      const tag = node.tagName.toLowerCase();
      if (['script', 'style', 'noscript', 'svg', 'path', 'template'].includes(tag)) return;
      if (!isVisible(node)) return;

      const indent = '  '.repeat(Math.min(depth, 6));
      let nextDepth = depth;

      if (isInteractive(node)) {
        const uid = nextUid++;
        uidToElement.set(uid, node);
        elementCount++;
        const role = node.getAttribute('role') || tag;
        const label = elementLabel(node);
        const attrs = [];
        if (tag === 'input') {
          attrs.push(`type=${node.type || 'text'}`);
          if (node.type !== 'password' && node.value) {
            attrs.push(`value="${cleanText(node.value, 60)}"`);
          }
          if (node.checked) attrs.push('checked');
        } else if (tag === 'select') {
          attrs.push(`value="${cleanText(node.value, 60)}"`);
        } else if (tag === 'a' && node.getAttribute('href')) {
          attrs.push(`href="${cleanText(node.getAttribute('href'), 80)}"`);
        }
        const attrStr = attrs.length ? ` (${attrs.join(', ')})` : '';
        const labelStr = label ? ` "${label}"` : '';
        if (!pushLine(`${indent}[uid=${uid}] ${role}${labelStr}${attrStr}`)) return;
        // Interactive leaf elements don't need duplicate inner text lines unless they contain other interactive children
        if (['button', 'a', 'input', 'textarea', 'select'].includes(tag)) {
          return;
        }
        nextDepth = depth + 1;
      } else if (/^h[1-6]$/.test(tag)) {
        const txt = cleanText(node.innerText || node.textContent || '', 200);
        if (txt) {
          if (!pushLine(`${indent}<${tag}> ${txt}`)) return;
          return;
        }
      } else if (['nav', 'main', 'header', 'footer', 'form', 'section', 'article'].includes(tag)) {
        const aria = node.getAttribute('aria-label');
        const label = aria ? ` "${cleanText(aria, 60)}"` : '';
        if (!pushLine(`${indent}<${tag}${label}>`)) return;
        nextDepth = depth + 1;
      }

      for (const child of node.childNodes) {
        if (truncated) break;
        walk(child, nextDepth);
      }
    }

    walk(root, 0);

    return {
      url: location.href,
      title: document.title || '',
      tree: lines.join('\n'),
      elementCount,
      truncated,
    };
  }

  function clickUid(uid) {
    const el = uidToElement.get(Number(uid));
    if (!el || !el.isConnected) {
      throw new Error(`Element uid=${uid} not found or detached; call take_snapshot again.`);
    }
    el.scrollIntoView({ block: 'center', inline: 'center', behavior: 'instant' });
    if (typeof el.focus === 'function') el.focus();
    el.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, cancelable: true, view: window }));
    el.dispatchEvent(new MouseEvent('mouseup', { bubbles: true, cancelable: true, view: window }));
    if (typeof el.click === 'function') {
      el.click();
    } else {
      el.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, view: window }));
    }
    return {
      clicked: true,
      uid: Number(uid),
      tag: el.tagName.toLowerCase(),
      url: location.href,
    };
  }

  function setNativeValue(el, value) {
    const tag = el.tagName.toLowerCase();
    const proto =
      tag === 'textarea'
        ? window.HTMLTextAreaElement?.prototype
        : tag === 'select'
          ? window.HTMLSelectElement?.prototype
          : window.HTMLInputElement?.prototype;
    const desc = proto ? Object.getOwnPropertyDescriptor(proto, 'value') : null;
    if (desc && typeof desc.set === 'function') {
      desc.set.call(el, value);
    } else {
      el.value = value;
    }
  }

  function fillUid(uid, value, submit = false) {
    const el = uidToElement.get(Number(uid));
    if (!el || !el.isConnected) {
      throw new Error(`Element uid=${uid} not found or detached; call take_snapshot again.`);
    }
    el.scrollIntoView({ block: 'center', inline: 'center', behavior: 'instant' });
    if (typeof el.focus === 'function') el.focus();

    const strVal = String(value ?? '');
    if (el.isContentEditable) {
      el.textContent = strVal;
    } else {
      setNativeValue(el, strVal);
    }
    el.dispatchEvent(new Event('input', { bubbles: true }));
    el.dispatchEvent(new Event('change', { bubbles: true }));

    if (submit) {
      el.dispatchEvent(
        new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', bubbles: true, cancelable: true })
      );
      el.dispatchEvent(
        new KeyboardEvent('keyup', { key: 'Enter', code: 'Enter', bubbles: true })
      );
      if (el.form && typeof el.form.requestSubmit === 'function') {
        el.form.requestSubmit();
      } else if (el.form && typeof el.form.submit === 'function') {
        el.form.submit();
      }
    }

    return {
      filled: true,
      uid: Number(uid),
      tag: el.tagName.toLowerCase(),
      submitted: Boolean(submit),
    };
  }

  function pressKey(key, modifiers = []) {
    const target = document.activeElement || document.body || document.documentElement;
    const mods = new Set((modifiers || []).map((m) => String(m).toLowerCase()));
    const init = {
      key: String(key),
      code: String(key),
      ctrlKey: mods.has('ctrl') || mods.has('control'),
      shiftKey: mods.has('shift'),
      altKey: mods.has('alt') || mods.has('option'),
      metaKey: mods.has('meta') || mods.has('cmd') || mods.has('command'),
      bubbles: true,
      cancelable: true,
    };
    target.dispatchEvent(new KeyboardEvent('keydown', init));
    target.dispatchEvent(new KeyboardEvent('keypress', init));
    target.dispatchEvent(new KeyboardEvent('keyup', init));
    if (key === 'Enter' && target.form && typeof target.form.requestSubmit === 'function') {
      target.form.requestSubmit();
    }
    return {
      pressed: String(key),
      targetTag: target.tagName ? target.tagName.toLowerCase() : 'document',
    };
  }

  window.__supergravity_browser = {
    drainConsole() {
      return consoleBuffer.splice(0, consoleBuffer.length);
    },
    getMeta() {
      return {
        url: location.href,
        title: document.title || '',
        readyState: document.readyState,
      };
    },
    snapshot,
    clickUid,
    fillUid,
    pressKey,
  };
})();
