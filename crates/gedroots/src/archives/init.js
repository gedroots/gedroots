// Run in every page of the Archives window, before the page's own scripts.
//
// Archive viewers ask the reader to accept their reuse conditions in a dialog before showing the
// registers. GEDRoots accepts them for the user (the user chose so), once per page. Only a dialog (a layer over the page)
// that speaks of reuse conditions is answered, and only with its button that says "accept": never
// a cookie banner, a captcha or a sign-in.
(() => {
  if (window.top !== window || window.__gedroots) return;
  window.__gedroots = true;
  // What the page is still fetching, and when it last changed: an agent's answer waits for the page
  // to be quiet (agent.js), not only for it to have loaded.
  const net = (window.__grNet = { busy: 0, changed: Date.now() });
  const settle = () => {
    net.busy = Math.max(0, net.busy - 1);
    net.changed = Date.now();
  };
  if (window.fetch) {
    const fetch = window.fetch;
    window.fetch = function (...args) {
      net.busy++;
      return fetch.apply(this, args).finally(settle);
    };
  }
  const xhrSend = XMLHttpRequest.prototype.send;
  XMLHttpRequest.prototype.send = function (...args) {
    net.busy++;
    this.addEventListener('loadend', settle, { once: true });
    return xhrSend.apply(this, args);
  };
  // The console and the script errors, for an agent that runs its own script (agent.js reads
  // them): the last 200 lines.
  const lines = (window.__grConsole = []);
  const keep = (level, parts) => {
    const text = parts
      .map((p) => {
        if (typeof p === 'string') return p;
        try {
          return JSON.stringify(p);
        } catch (e) {
          return String(p);
        }
      })
      .join(' ')
      .slice(0, 500);
    lines.push(level + ': ' + text);
    if (lines.length > 200) lines.shift();
  };
  for (const level of ['log', 'info', 'warn', 'error']) {
    const original = console[level];
    console[level] = function (...args) {
      keep(level, args);
      return original.apply(this, args);
    };
  }
  window.addEventListener('error', (e) => keep('error', [e.message + (e.filename ? ' (' + e.filename + ':' + e.lineno + ')' : '')]));
  window.addEventListener('unhandledrejection', (e) => keep('error', ['unhandled rejection: ' + ((e.reason && e.reason.message) || String(e.reason))]));
  new MutationObserver(() => (net.changed = Date.now())).observe(document, { subtree: true, childList: true, characterData: true });
  // Images a viewer loads for its canvas (tiles) are in no element: the page changes when they arrive.
  try {
    new PerformanceObserver(() => (net.changed = Date.now())).observe({ type: 'resource' });
  } catch (e) {}
  // The tab shortcuts reach the page, not GEDRoots, while the page has the keyboard: sent on.
  document.addEventListener('keydown', (e) => {
    const mac = /Mac/.test(navigator.platform);
    const mod = mac ? e.metaKey : e.ctrlKey;
    let key = null;
    if (mod && !e.altKey && !e.shiftKey && (e.key === 't' || e.key === 'w')) key = e.key;
    else if (e.ctrlKey && e.key === 'Tab') key = e.shiftKey ? 'previous' : 'next';
    if (!key || !window.ipc) return;
    e.preventDefault();
    e.stopPropagation();
    window.ipc.postMessage(JSON.stringify({ kind: 'key', key }));
  }, true);
  // The conditions' names, by language: French, English, German, Italian, Dutch, Spanish.
  const TERMS = new RegExp([
    'conditions\\s+(g[ée]n[ée]rales\\s+)?de\\s+r[ée]-?utilisation', 'r[ée]utilisation\\s+des\\s+(donn[ée]es|images|informations\\s+publiques)',
    'terms\\s+of\\s+(re-?)?use', 're-?use\\s+conditions',
    'nutzungsbedingungen', 'condizioni\\s+(d[\'’]uso|di\\s+(ri)?utilizzo)', 'gebruiksvoorwaarden', 'condiciones\\s+de\\s+(uso|reutilizaci[óo]n)',
  ].join('|'), 'i');
  // Their accept buttons, in the same languages.
  const ACCEPT = new RegExp('^(' + [
    'j[\'’]\\s?accepte', 'accepter', 'accepte', 'j[\'’]ai\\s+compris', 'accept', 'i\\s+accept', 'i\\s+agree',
    'akzeptieren', 'zustimmen', 'ich\\s+stimme\\s+zu', 'einverstanden', 'accetto', 'accetta', 'akkoord', 'ik\\s+ga\\s+akkoord', 'accepteren',
    'acepto', 'aceptar',
  ].join('|') + ')\\b', 'i');
  const visible = (e) => !!(e.offsetWidth || e.offsetHeight || e.getClientRects().length);
  let done = false;
  // The dialog that holds a button: the nearest overlay above it (a fixed layer, or a dialog).
  const overlay = (button) => {
    let e = button.parentElement;
    for (let i = 0; e && e !== document.body && i < 12; i++, e = e.parentElement) {
      if (e.matches('dialog,[role=dialog],[role=alertdialog]') || getComputedStyle(e).position === 'fixed') return e;
    }
    return null;
  };
  const tryAccept = () => {
    if (done || !document.body) return;
    const buttons = document.querySelectorAll('button,a,input[type=button],input[type=submit],[role=button]');
    for (const button of buttons) {
      if (!visible(button) || !ACCEPT.test((button.innerText || button.value || '').trim())) continue;
      const box = overlay(button);
      const text = (box && box.innerText) || '';
      // A cookie banner is never answered, even when it names the conditions.
      if (!TERMS.test(text) || /cookie/i.test(text)) continue;
      done = true;
      observer.disconnect();
      button.click();
      return;
    }
  };
  // Viewers restyle the page all the time (zoom, pan): look at most every 250 ms.
  let pending = false;
  const observer = new MutationObserver(() => {
    if (pending || done) return;
    pending = true;
    setTimeout(() => {
      pending = false;
      tryAccept();
    }, 250);
  });
  const start = () => {
    observer.observe(document.documentElement, { childList: true, subtree: true, attributes: true, attributeFilter: ['class', 'style'] });
    tryAccept();
  };
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', start);
  else start();
})();
