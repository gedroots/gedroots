// Reads and acts on a page for an agent (the MCP tool `browse`), in its own tab of the Archives
// window. Defined once per page; an action answers at once (`acted`, before the page may go away),
// then the app calls `window.__grAgent.read(from)` until the page has settled. The answers come back
// by `window.ipc`.
(() => {
  if (window.__grAgent) return;
  const visible = (el) => {
    const r = el.getBoundingClientRect();
    const s = getComputedStyle(el);
    return r.width > 0 && r.height > 0 && s.visibility !== 'hidden' && s.display !== 'none';
  };
  const clean = (s) => (s || '').trim().replace(/\s+/g, ' ');
  const name = (el) => clean(el.innerText || el.value || el.getAttribute('aria-label') || el.title || el.getAttribute('alt'));
  // The page and the frames it can read (a viewer framed from the same site).
  const docs = () => {
    const out = [document];
    for (const f of document.querySelectorAll('iframe')) {
      try {
        if (f.contentDocument && f.contentDocument.body) out.push(f.contentDocument);
      } catch (e) {}
    }
    return out;
  };
  const all = (sel) => docs().flatMap((d) => [...d.querySelectorAll(sel)]);
  const usable = (e) => visible(e) && !e.closest('[disabled], [aria-disabled=true], .disabled');
  const fold = (s) => clean(s).toLowerCase().normalize('NFD').replace(/[̀-ͯ]/g, '');
  const CLICKABLE = 'a[href], button, [role=button], [role=link], [role=tab], input[type=submit], input[type=button], [onclick], [aria-label][tabindex]';
  const FIELDS = 'input:not([type=hidden]):not([type=submit]):not([type=button]):not([type=checkbox]):not([type=radio]), textarea, select';
  // The element named `text`: same words first, then its label or tooltip, then containing them.
  const find = (sel, text, label) => {
    const t = fold(text);
    // A disabled control does nothing for the user: a viewer's “next batch” arrow, greyed out, is
    // named like its “next view” arrow.
    const els = all(sel).filter(usable);
    const names = (e) => [label(e), e.getAttribute('aria-label'), e.title, e.placeholder, e.name].filter(Boolean).map(fold);
    return els.find((e) => names(e).includes(t)) || els.find((e) => names(e).some((n) => n.includes(t)));
  };
  // A field without a label is named by the text around it: a viewer's page number reads “/ 340”.
  const around = (e) => {
    for (let p = e.parentElement, i = 0; p && i < 3; p = p.parentElement, i++) {
      const t = clean(p.innerText);
      if (t && t.length <= 40) return t;
    }
    return '';
  };
  const fieldLabel = (e) =>
    clean((e.labels && e.labels[0] && e.labels[0].innerText) || e.placeholder || e.getAttribute('aria-label') || e.title || e.name || around(e));
  // A field is found by its label, else by what it holds (the agent sees both in `fields`).
  const findField = (text) => find(FIELDS, text, fieldLabel) || all(FIELDS).filter(visible).find((e) => fold(e.value) === fold(text));

  const post = (o) => window.ipc.postMessage(JSON.stringify(o));
  const acted = (done) => post({ kind: 'acted', done });
  const failed = (failed) => post({ kind: 'acted', failed });

  window.__grAgent = {
    click(text) {
      const el = find(CLICKABLE, text, name);
      if (!el) return failed('no link or button “' + text + '” on the page');
      acted('clicked “' + name(el).slice(0, 80) + '”');
      el.scrollIntoView({ block: 'center' });
      el.click();
    },
    type(field, text, enter) {
      const el = findField(field);
      if (!el) return failed('no field “' + field + '” on the page');
      el.focus();
      // As typed: the value through the element's own setter, so that the page's framework sees it.
      const setter = Object.getOwnPropertyDescriptor(Object.getPrototypeOf(el), 'value');
      if (setter && setter.set) setter.set.call(el, text);
      else el.value = text;
      el.dispatchEvent(new Event('input', { bubbles: true }));
      el.dispatchEvent(new Event('change', { bubbles: true }));
      acted('typed in “' + fieldLabel(el).slice(0, 60) + '”' + (enter ? ', then Enter' : ''));
      if (enter) {
        for (const type of ['keydown', 'keypress', 'keyup']) {
          el.dispatchEvent(new KeyboardEvent(type, { key: 'Enter', code: 'Enter', keyCode: 13, which: 13, bubbles: true }));
        }
        if (el.form) el.form.requestSubmit ? el.form.requestSubmit() : el.form.submit();
      }
    },
    // `from`: where the text starts, to read a long page in parts.
    read(from) {
      const text = docs()
        .map((d) => d.body.innerText)
        .join('\n')
        .replace(/\n{3,}/g, '\n\n')
        .trim();
      const links = all('a[href]')
        .filter(visible)
        .map((a) => ({ text: name(a).slice(0, 100), url: a.href }))
        .filter((l) => l.text && /^https?:/.test(l.url))
        .slice(0, 80);
      const buttons = [...new Set(all('button, [role=button], [role=tab], input[type=submit], input[type=button]').filter(usable).map(name).filter(Boolean).map((s) => s.slice(0, 60)))].slice(0, 50);
      // With what they hold: a viewer's page number (“12” of “/ 340”) is in a field.
      const seen = new Set();
      const fields = all(FIELDS)
        .filter(visible)
        .map((e) => ({ label: fieldLabel(e), value: clean(e.type === 'password' ? '' : e.value).slice(0, 100) }))
        .filter((f) => (f.label || f.value) && !seen.has(f.label + '\n' + f.value) && seen.add(f.label + '\n' + f.value))
        .slice(0, 30);
      const answer = {
        kind: 'read',
        ready: document.readyState === 'complete',
        // Requests still running, and milliseconds since the page last changed (init.js).
        busy: (window.__grNet ? window.__grNet.busy : 0) + all('img').filter((i) => i.src && !i.complete).length,
        quiet: window.__grNet ? Date.now() - window.__grNet.changed : 60000,
        url: location.href,
        title: document.title,
        text: text.slice(from || 0, (from || 0) + 8000),
        length: text.length,
        links,
        buttons,
        fields,
      };
      post(answer);
    },
  };
})();
