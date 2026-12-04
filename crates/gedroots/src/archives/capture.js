// Enter Record… in the Archives window: the original image of the view shown, sent to the app in
// base64. Everything is fetched by the page itself, with its own session.
//
// The view shown, not the last one loaded: viewers load the next views ahead of time.
// 1. An image the page loaded whose file is named like the view in the page's address (Ligeo
//    visualizer: `…/ark:/…/{uuid}` shows `/images/{uuid}.jpg`, the original; `?img=…_0167.jpg`).
// 2. IIIF (the image standard of many archive viewers), whole and at full size, asked of the image
//    server: the canvas named in the page's address, looked up in the manifest the page loaded
//    (Ligeo Monocle: `?id=…/canvas/0/70`), else the image whose tiles the page loaded last.
// 3. Otherwise the largest image the page downloaded (viewers that draw a JPEG in a canvas) or
//    shows.
// 4. Otherwise the viewer's canvas, at the size of the screen.
(async () => {
  const send = (o) => window.ipc.postMessage(JSON.stringify(Object.assign({ kind: 'capture' }, o)));
  const base64 = async (blob) => {
    const bytes = new Uint8Array(await blob.arrayBuffer());
    let s = '';
    for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode.apply(null, bytes.subarray(i, i + 0x8000));
    return btoa(s);
  };
  const image = async (url) => {
    const r = await fetch(url, { credentials: 'include' }).catch(() => null);
    if (!r || !r.ok) return null;
    const b = await r.blob();
    return b.type.startsWith('image/') && b.size > 20000 ? b : null;
  };
  // A page of a register, not a banner or a background: large on both sides, not a strip.
  const looksLikeRecord = async (b) => {
    const bitmap = await createImageBitmap(b).catch(() => null);
    if (!bitmap) return false;
    const [w, h] = [bitmap.width, bitmap.height];
    return Math.min(w, h) >= 1000 && Math.max(w, h) / Math.min(w, h) <= 2.2;
  };
  const json = async (url) => {
    const r = await fetch(url, { credentials: 'include' }).catch(() => null);
    return r && r.ok ? r.json().catch(() => null) : null;
  };
  // The whole image at full size, from a IIIF Image API service.
  const iiif = async (base) => {
    base = base.replace(/\/(info\.json)?$/, '');
    const info = await json(base + '/info.json');
    const v3 = JSON.stringify((info && info['@context']) || '').includes('/3/');
    return (await image(base + (v3 ? '/full/max/0/default.jpg' : '/full/full/0/default.jpg'))) ||
      (await image(base + (v3 ? '/full/full/0/default.jpg' : '/full/max/0/default.jpg')));
  };
  const done = async (b, via) => send({ ok: true, via, mime: b.type, data: await base64(b) });
  const stem = (url) => {
    const file = decodeURIComponent(url.split(/[?#]/)[0].replace(/\/+$/, '')).split('/').pop() || '';
    return file.replace(/\.(jpe?g|png|webp|tiff?|jp2)$/i, '');
  };
  try {
    const loaded = performance.getEntriesByType('resource').map((e) => e.name);
    const IIIF = /^(.*?)\/(full|square|\d+,\d+,\d+,\d+|pct:[\d.,]+)\/(full|max|\^?!?\d*,?\d*|pct:[\d.]+)\/!?\d+(\.\d+)?\/(default|color|gray|bitonal|native)\.(jpg|jpeg|png|webp)(\?.*)?$/i;
    const here = decodeURIComponent(location.href);

    // 1. The file named like the view in the page's address.
    const ids = new Set(here.split(/[/?&=#]/).map((s) => s.replace(/\.(jpe?g|png|webp|tiff?|jp2)$/i, '')).filter((s) => s.length >= 8 && /\d/.test(s)));
    for (let i = loaded.length - 1; i >= 0; i--) {
      const url = loaded[i];
      const m = url.match(IIIF);
      if (m && ids.has(stem(m[1]))) {
        const b = await iiif(m[1]);
        if (b) return done(b, 'iiif');
      } else if (/\.(jpe?g|png|webp)(\?|$)/i.test(url) && ids.has(stem(url))) {
        const b = await image(url);
        if (b) return done(b, 'file');
      }
    }

    // 2. IIIF: the canvas named in the page's address, in the manifest the page loaded.
    const canvasId = (here.match(/https?:\/\/[^\s?&#]*\/canvas\/[^\s?&#]*/) || [])[0];
    if (canvasId) {
      for (const url of loaded.filter((u) => /manifest/i.test(u)).reverse()) {
        const m = await json(url);
        if (!m) continue;
        const canvases = (m.sequences || []).flatMap((s) => s.canvases || []).concat(m.items || []);
        const canvas = canvases.find((c) => (c['@id'] || c.id) === canvasId);
        if (!canvas) continue;
        const v2 = canvas.images && canvas.images[0] && canvas.images[0].resource;
        const v3 = canvas.items && canvas.items[0] && canvas.items[0].items && canvas.items[0].items[0] && canvas.items[0].items[0].body;
        const res = v2 || v3;
        let service = res && res.service;
        if (Array.isArray(service)) service = service[0];
        const base = service && (service['@id'] || service.id);
        const b = (base && (await iiif(base))) || (res && (await image(res['@id'] || res.id)));
        if (b) return done(b, 'iiif');
      }
    }
    // Otherwise the image whose tiles the page loaded last.
    for (let i = loaded.length - 1; i >= 0; i--) {
      const m = loaded[i].match(IIIF);
      if (!m) continue;
      const b = await iiif(m[1]);
      if (b) return done(b, 'iiif');
      break;
    }

    // 3. The largest image downloaded, then the largest shown, if it looks like a record (a notice
    //    page's background or banner is not one). Style sheets' images are never records.
    const skip = /thumb|vignette|miniature|logo|icon|sprite|picto|banner|avatar/i;
    const entries = performance.getEntriesByType('resource');
    const candidates = entries
      .filter((e) => e.initiatorType !== 'css' && /\.(jpe?g|png|webp)(\?|$)/i.test(e.name) && !skip.test(e.name))
      .sort((a, b) => (b.decodedBodySize || 0) - (a.decodedBodySize || 0))
      .slice(0, 3)
      .map((e) => e.name);
    const shown = [...document.images]
      .filter((i) => i.naturalWidth * i.naturalHeight > 250000 && !skip.test(i.src))
      .sort((a, b) => b.naturalWidth * b.naturalHeight - a.naturalWidth * a.naturalHeight)
      .map((i) => i.src);
    let best = null;
    for (const url of [...candidates, ...shown.slice(0, 1)]) {
      const b = await image(url);
      if (b && (!best || b.size > best.size) && (await looksLikeRecord(b))) best = b;
    }
    if (best) return done(best, 'file');

    // 4. The viewer's canvas.
    const canvas = [...document.querySelectorAll('canvas')].sort((a, b) => b.width * b.height - a.width * a.height)[0];
    if (canvas && canvas.width * canvas.height > 250000) {
      const url = canvas.toDataURL('image/jpeg', 0.92);
      return send({ ok: true, via: 'screen', mime: 'image/jpeg', data: url.slice(url.indexOf(',') + 1) });
    }
    send({ ok: false });
  } catch (e) {
    send({ ok: false, error: String(e) });
  }
})();
