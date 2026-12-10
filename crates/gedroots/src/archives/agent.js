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
  // A link that shows only an icon (a register's permalink): its image's or tooltip's words, or
  // where it leads.
  const iconName = (a) => {
    const inner = a.querySelector('img[alt], img[title], [title], [aria-label]');
    const words = clean(
      a.getAttribute('data-original-title') || a.getAttribute('data-title') ||
        (inner && (inner.getAttribute('alt') || inner.getAttribute('title') || inner.getAttribute('aria-label')))
    );
    if (words) return words;
    try {
      const u = new URL(a.href);
      return `[icon] ${u.host}${u.pathname === '/' ? '' : u.pathname}`;
    } catch (e) {
      return '';
    }
  };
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
  const BOXES = 'input[type=checkbox], input[type=radio], [role=checkbox], [role=radio], [role=switch]';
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
  const checked = (b) => (b.matches('input') ? b.checked : b.getAttribute('aria-checked') === 'true');
  const findField = (text) => find(FIELDS, text, fieldLabel) || all(FIELDS).filter(visible).find((e) => fold(e.value) === fold(text));

  const post = (o) => window.ipc.postMessage(JSON.stringify(o));
  const acted = (done) => post({ kind: 'acted', done });
  const failed = (failed) => post({ kind: 'acted', failed });

  window.__grAgent = {
    click(text) {
      const el = find(CLICKABLE, text, name);
      if (!el) {
        // A box to tick, named by its label: a site styles it, so the box itself may be hidden.
        const box = find(BOXES, text, fieldLabel) || all(BOXES).find((b) => b.labels && [...b.labels].some((l) => fold(l.innerText) === fold(text)));
        if (!box) return failed('no link, button or box “' + text + '” on the page');
        const target = visible(box) ? box : (box.labels && box.labels[0]) || box;
        target.scrollIntoView({ block: 'center' });
        target.click();
        return acted((checked(box) ? 'ticked “' : 'unticked “') + fieldLabel(box).slice(0, 60) + '”');
      }
      acted('clicked “' + name(el).slice(0, 80) + '”');
      el.scrollIntoView({ block: 'center' });
      el.click();
    },
    type(field, text, enter) {
      const el = findField(field);
      if (!el) return failed('no field “' + field + '” on the page');
      el.focus();
      if (el.tagName === 'SELECT') {
        // A list: the choice by what it shows (“Deaths”), else by its value (“D”).
        const opts = [...el.options];
        const t = fold(text);
        const opt = opts.find((o) => fold(o.text) === t || fold(o.value) === t) || opts.find((o) => fold(o.text).includes(t));
        if (!opt) return failed('no choice “' + text + '” in “' + fieldLabel(el).slice(0, 60) + '”: ' + opts.map((o) => clean(o.text)).filter(Boolean).slice(0, 40).join(', '));
        text = opt.value;
      }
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
    // An agent's own script, as the body of an async function: what it returns, as JSON.
    async script(code) {
      try {
        const run = new (Object.getPrototypeOf(async function () {}).constructor)(code);
        const value = await run();
        let result;
        try {
          result = JSON.stringify(value === undefined ? null : value);
        } catch (e) {
          result = JSON.stringify(String(value));
        }
        post({ kind: 'acted', done: 'the script ran', result: result === undefined ? 'null' : result });
      } catch (e) {
        // WebKit's stack leaves out the message.
        failed(('the script failed: ' + String(e) + (e && e.stack ? '\n' + e.stack : '')).slice(0, 1000));
      }
    },
    // The whole text and links: the app folds numbered runs (a viewer's list of images) and
    // keeps the part from `from` (`agent.rs`).
    read() {
      const text = docs()
        .map((d) => d.body.innerText)
        .join('\n')
        .replace(/\n{3,}/g, '\n\n')
        .trim();
      const links = all('a[href]')
        .filter(visible)
        .map((a) => ({ text: (name(a) || iconName(a)).slice(0, 100), url: a.href }))
        .filter((l) => l.text && /^https?:/.test(l.url))
        .slice(0, 600);
      const buttons = [...new Set(all('button, [role=button], [role=tab], input[type=submit], input[type=button]').filter(usable).map(name).filter(Boolean).map((s) => s.slice(0, 60)))].slice(0, 50);
      // With what they hold: a viewer's page number (“12” of “/ 340”) is in a field.
      const seen = new Set();
      const fields = all(FIELDS)
        .filter(visible)
        .map((e) => {
          if (e.tagName !== 'SELECT') return { label: fieldLabel(e), value: clean(e.type === 'password' ? '' : e.value).slice(0, 100) };
          const shown = e.selectedOptions && e.selectedOptions[0] ? clean(e.selectedOptions[0].text) : '';
          const options = [...e.options].map((o) => clean(o.text).slice(0, 60)).filter(Boolean).slice(0, 40);
          return { label: fieldLabel(e), value: shown.slice(0, 100), options };
        })
        .filter((f) => (f.label || f.value) && !seen.has(f.label + '\n' + f.value) && seen.add(f.label + '\n' + f.value))
        .slice(0, 30);
      // The boxes, styled ones too: a site often hides the input and draws its label.
      const boxes = all(BOXES)
        .filter((b) => visible(b) || (b.labels && [...b.labels].some(visible)))
        .map((b) => ({ label: fieldLabel(b).slice(0, 80), checked: checked(b) }))
        .filter((f) => f.label && !seen.has('box\n' + f.label) && seen.add('box\n' + f.label))
        .slice(0, 30);
      fields.push(...boxes);
      const answer = {
        kind: 'read',
        ready: document.readyState === 'complete',
        // Requests still running, and milliseconds since the page last changed (init.js).
        busy: (window.__grNet ? window.__grNet.busy : 0) + all('img').filter((i) => i.src && !i.complete).length,
        quiet: window.__grNet ? Date.now() - window.__grNet.changed : 60000,
        url: location.href,
        title: document.title,
        text,
        links,
        buttons,
        fields,
        // The console since the last read (init.js), emptied: the app keeps it until it answers.
        console: window.__grConsole ? window.__grConsole.splice(0) : [],
      };
      post(answer);
    },
  };
})();
