// Enter Record… in the Archives window: the image of the act shown, sent to the app in base64.
//
// 1. IIIF (the image standard of many archive viewers): the image whose tiles the page loaded
//    last, whole and at full size, asked of the same image server.
// 2. Otherwise the largest image the page downloaded (viewers that load the page's JPEG and draw
//    it in a canvas) or shows.
// 3. Otherwise the viewer's canvas, at the size of the screen.
// Everything is fetched by the page itself, with its own session.
(async () => {
  const send = (o) => window.ipc.postMessage(JSON.stringify(Object.assign({ kind: 'capture' }, o)));
  const base64 = async (blob) => {
    const bytes = new Uint8Array(await blob.arrayBuffer());
    let s = '';
    for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode.apply(null, bytes.subarray(i, i + 0x8000));
    return btoa(s);
  };
  const image = async (url) => {
    const r = await fetch(url, { credentials: 'include' });
    if (!r.ok) return null;
    const b = await r.blob();
    return b.type.startsWith('image/') && b.size > 20000 ? b : null;
  };
  try {
    const loaded = performance.getEntriesByType('resource');
    // 1. IIIF Image API: {base}/{region}/{size}/{rotation}/{quality}.{format}
    const IIIF = /^(.*?)\/(full|square|\d+,\d+,\d+,\d+|pct:[\d.,]+)\/(full|max|\^?!?\d*,?\d*|pct:[\d.]+)\/!?\d+(\.\d+)?\/(default|color|gray|bitonal|native)\.(jpg|jpeg|png|webp)(\?.*)?$/i;
    for (let i = loaded.length - 1; i >= 0; i--) {
      const m = loaded[i].name.match(IIIF);
      if (!m) continue;
      const base = m[1];
      let v3 = false;
      try {
        const info = await (await fetch(base + '/info.json', { credentials: 'include' })).json();
        v3 = JSON.stringify(info['@context'] || '').includes('/3/');
      } catch (e) {}
      const b = (await image(base + (v3 ? '/full/max/0/default.jpg' : '/full/full/0/default.jpg'))) ||
        (await image(base + (v3 ? '/full/full/0/default.jpg' : '/full/max/0/default.jpg')));
      if (b) return send({ ok: true, via: 'iiif', mime: b.type, data: await base64(b) });
      break;
    }
    // 2. The largest image downloaded, then the largest shown.
    const skip = /thumb|vignette|miniature|logo|icon|sprite|picto|banner|avatar/i;
    const candidates = loaded
      .filter((e) => /\.(jpe?g|png|webp)(\?|$)/i.test(e.name) && !skip.test(e.name))
      .sort((a, b) => (b.decodedBodySize || 0) - (a.decodedBodySize || 0))
      .slice(0, 3)
      .map((e) => e.name);
    const shown = [...document.images]
      .filter((i) => i.naturalWidth * i.naturalHeight > 250000 && !skip.test(i.src))
      .sort((a, b) => b.naturalWidth * b.naturalHeight - a.naturalWidth * a.naturalHeight)
      .map((i) => i.src);
    let best = null;
    for (const url of [...candidates, ...shown.slice(0, 1)]) {
      const b = await image(url).catch(() => null);
      if (b && (!best || b.size > best.size)) best = b;
    }
    if (best) return send({ ok: true, via: 'file', mime: best.type, data: await base64(best) });
    // 3. The viewer's canvas.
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
