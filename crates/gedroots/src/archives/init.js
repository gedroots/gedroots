// Run in every page of the Archives window, before the page's own scripts.
//
// Archive viewers ask the reader to accept their reuse conditions in a dialog before showing the
// registers. GEDRoots accepts them for the user (the user chose so), once per page. Only a dialog (a layer over the page)
// that speaks of reuse conditions is answered, and only with its button that says "accept": never
// a cookie banner, a captcha or a sign-in.
(() => {
  if (window.top !== window || window.__gedroots) return;
  window.__gedroots = true;
  const TERMS = /conditions\s+(g[ée]n[ée]rales\s+)?de\s+r[ée]-?utilisation|r[ée]utilisation\s+des\s+(donn[ée]es|images|informations\s+publiques)|terms\s+of\s+re-?use|re-?use\s+conditions/i;
  const ACCEPT = /^(j['’]\s?accepte|accepter|accepte|accept|i\s+accept|i\s+agree|j['’]ai\s+compris)\b/i;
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
      if (!box || !TERMS.test(box.innerText || '')) continue;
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
