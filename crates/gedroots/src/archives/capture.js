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
  // With the page's session; an image server of another site may refuse that (CORS) and accept
  // the request without it (Antenati).
  const get = async (url) => {
    const r = await fetch(url, { credentials: 'include' }).catch(() => null);
    if (r && r.ok) return r;
    return fetch(url, { credentials: 'omit' }).catch(() => null);
  };
  const image = async (url) => {
    const r = await get(url);
    if (!r || !r.ok) return null;
    const b = await r.blob();
    return b.type.startsWith('image/') && b.size > 20000 ? b : null;
  };
  // A page of a register, not a banner or a background: not a strip, and large, or shown large
  // (an image that fills most of the window's height or width is what the person is reading:
  // PARES shows 878×1260, portrait in a landscape window).
  const looksLikeRecord = async (b, shownLarge) => {
    const bitmap = await createImageBitmap(b).catch(() => null);
    if (!bitmap) return false;
    const [w, h] = [bitmap.width, bitmap.height];
    return Math.max(w, h) / Math.min(w, h) <= 2.2 && (Math.min(w, h) >= 1000 || (shownLarge && Math.min(w, h) >= 500));
  };
  const json = async (url) => {
    const r = await get(url);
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
  const done = async (b, via) => (send({ ok: true, via, mime: b.type, data: await base64(b) }), true);
  const stem = (url) => {
    const file = decodeURIComponent(url.split(/[?#]/)[0].replace(/\/+$/, '')).split('/').pop() || '';
    return file.replace(/\.(jpe?g|png|webp|tiff?|jp2)$/i, '');
  };
  // The page may still be loading the view: look again a few times before giving up.
  // Looks in one frame: the page, or a viewer framed in it from the same site (szukajwarchiwach).
  const attempt = async (frame) => {
    const { document, performance, location } = frame;
    const loaded = performance.getEntriesByType('resource').map((e) => e.name);
    const IIIF = /^(.*?)\/(full|square|\d+,\d+,\d+,\d+|pct:[\d.,]+)\/(full|max|\^?!?\d*,?\d*|pct:[\d.]+)\/!?\d+(\.\d+)?\/(default|color|gray|bitonal|native)\.(jpg|jpeg|png|webp)(\?.*)?$/i;
    const here = decodeURIComponent(location.href);
    // The IIIF image a loaded URL belongs to: a tile, or its info.json (a viewer asks the
    // info.json of a new view before any tile).
    const iiifBase = (url) => {
      const m = url.match(IIIF) || url.match(/^(.*)\/info\.json(\?.*)?$/);
      return m ? m[1] : null;
    };

    // 1. The file named like the view in the page's address.
    const ids = new Set(here.split(/[/?&=#]/).map((s) => s.replace(/\.(jpe?g|png|webp|tiff?|jp2)$/i, '')).filter((s) => s.length >= 6 && /\d/.test(s)));
    for (let i = loaded.length - 1; i >= 0; i--) {
      const url = loaded[i];
      const base = iiifBase(url);
      if (base && ids.has(stem(base))) {
        const b = await iiif(base);
        if (b) return done(b, 'iiif');
      } else if (/\.(jpe?g|png|webp)(\?|$)/i.test(url) && ids.has(stem(url))) {
        const b = await image(url);
        if (b) return done(b, 'file');
      }
    }
    // The view named in the address, not loaded yet, on the image server of a view that was
    // (Antenati: `…/detail/…/w63MDK6`, images at `iiif/2/w63MDK6`).
    const last = [...loaded].reverse().map(iiifBase).find(Boolean);
    const named = stem(location.href);
    if (last && named.length >= 6 && /\d/.test(named) && stem(last) !== named) {
      const b = await iiif(last.replace(/\/[^/]+$/, '/' + named));
      if (b) return done(b, 'iiif');
    }

    // 2. IIIF: the canvas named in the page's address, in the manifest the page loaded.
    const canvasId = (here.match(/https?:\/\/[^\s?&#]*\/canvas\/[^\s?&#]*/) || [])[0];
    if (canvasId) {
      for (const url of loaded.filter((u) => /manifest/i.test(u) && !/\.(js|webmanifest)(\?|$)/i.test(u)).reverse()) {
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
    if (last) {
      const b = await iiif(last);
      if (b) return done(b, 'iiif');
    }
    // Deep Zoom tiles of an IIPImage server, which also speaks IIIF (Porta fontium:
    // `iipsrv.fcgi?DeepZoom=/x/y.jp2_files/12/0_0.jpg` → `iipsrv.fcgi?IIIF=/x/y.jp2`).
    for (const url of [...loaded].reverse()) {
      const m = url.match(/^(.*?)\?DeepZoom=(.*?)_files\//);
      if (!m) continue;
      const b = await iiif(m[1] + '?IIIF=' + m[2]);
      if (b) return done(b, 'iiif');
      break;
    }

    // 3. The largest image downloaded, then the largest shown, if it looks like a record (a notice
    //    page's background or banner is not one). Style sheets' images are never records. An image
    //    may have no extension (Matricula serves them through `/image/…`): its type says.
    const skip = /thumb|vignette|miniature|logo|icon|sprite|picto|banner|avatar/i;
    const entries = performance.getEntriesByType('resource');
    const candidates = entries
      .filter((e) => e.initiatorType !== 'css' && !skip.test(e.name))
      .filter((e) => /\.(jpe?g|png|webp)(\?|$)/i.test(e.name) || (/^(img|fetch|xmlhttprequest|other)$/.test(e.initiatorType) && !/\.(js|mjs|css|json|svg|gif|ico|woff2?|ttf|html?)(\?|$)/i.test(e.name)))
      .sort((a, b) => (b.decodedBodySize || 0) - (a.decodedBodySize || 0))
      .slice(0, 6)
      .map((e) => e.name);
    const shown = [...document.images]
      .filter((i) => i.naturalWidth * i.naturalHeight > 250000 && !skip.test(i.src))
      .sort((a, b) => b.naturalWidth * b.naturalHeight - a.naturalWidth * a.naturalHeight)[0];
    const large = new Set();
    if (shown) {
      const r = shown.getBoundingClientRect();
      if (r.height >= 0.6 * frame.innerHeight || r.width >= 0.6 * frame.innerWidth) large.add(shown.src);
    }
    let best = null;
    for (const url of [...candidates, ...(shown ? [shown.src] : [])]) {
      const b = await image(url);
      if (b && (!best || b.size > best.size) && (await looksLikeRecord(b, large.has(url)))) best = b;
    }
    if (best) return done(best, 'file');
    // The image shown large, which the page's scripts may not read (an image server of another
    // site without CORS, szukajwarchiwach): the app downloads it itself.
    if (shown && large.has(shown.src) && /^https?:/.test(shown.src)) {
      const [w, h] = [shown.naturalWidth, shown.naturalHeight];
      if (Math.max(w, h) / Math.min(w, h) <= 2.2 && Math.min(w, h) >= 500 && !(await image(shown.src))) {
        send({ ok: true, via: 'file', url: shown.src });
        return true;
      }
    }

    // A record page that only shows a thumbnail but links its scan's IIIF image (Open Archives:
    // `/viewer/iiif.php?…&info_json=…/info.json`): that image, when the page links exactly one.
    const linked = new Set(
      [...document.querySelectorAll('a[href]')]
        .map((a) => decodeURIComponent(a.href).match(/(https?:\/\/[^\s?&#]+)\/info\.json/))
        .filter(Boolean)
        .map((m) => m[1]),
    );
    if (linked.size === 1) {
      const b = await iiif([...linked][0]);
      if (b) return done(b, 'iiif');
    }

    // 4. The viewer's canvas, once it shows something: an empty or all-black canvas (the viewer
    //    still loading) is not an image. A canvas drawn from another site's images cannot be read.
    const canvas = [...document.querySelectorAll('canvas')].sort((a, b) => b.width * b.height - a.width * a.height)[0];
    if (canvas && canvas.width * canvas.height > 250000) {
      try {
        const probe = document.createElement('canvas');
        probe.width = probe.height = 32;
        const ctx = probe.getContext('2d');
        ctx.drawImage(canvas, 0, 0, 32, 32);
        const px = ctx.getImageData(0, 0, 32, 32).data;
        let min = 255, max = 0;
        for (let i = 0; i < px.length; i += 4) {
          const v = (px[i] + px[i + 1] + px[i + 2]) / 3;
          min = Math.min(min, v);
          max = Math.max(max, v);
        }
        if (max - min > 24) {
          const url = canvas.toDataURL('image/jpeg', 0.92);
          send({ ok: true, via: 'screen', mime: 'image/jpeg', data: url.slice(url.indexOf(',') + 1) });
          return true;
        }
      } catch (e) {}
    }
    return false;
  };
  try {
    for (let i = 0; i < 3; i++) {
      // The page first, then the frames it can read (another site's frames cannot be read).
      const frames = [window, ...[...document.querySelectorAll('iframe')].map((f) => {
        try {
          return f.contentWindow && f.contentWindow.document && f.contentWindow;
        } catch (e) {
          return null;
        }
      }).filter(Boolean)];
      for (const frame of frames) if (await attempt(frame)) return;
      await new Promise((r) => setTimeout(r, 1500));
    }
    send({ ok: false });
  } catch (e) {
    send({ ok: false, error: String(e) });
  }
})();
