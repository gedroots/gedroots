// The MCP Apps side of a GEDRoots card: the JSON-RPC handshake with the host over postMessage,
// its theme and styles, the size of the card, and calls to GEDRoots' tools.
const gr = (() => {
  let next = 0;
  const pending = new Map();
  const on = {};
  const post = (msg) => window.parent.postMessage(msg, "*");
  const request = (method, params) =>
    new Promise((resolve, reject) => {
      const id = ++next;
      pending.set(id, { resolve, reject });
      post({ jsonrpc: "2.0", id, method, params });
    });
  const notify = (method, params) => post({ jsonrpc: "2.0", method, params });

  window.addEventListener("message", (e) => {
    const m = e.data;
    if (!m || m.jsonrpc !== "2.0") return;
    if (m.id !== undefined && !m.method) {
      const p = pending.get(m.id);
      if (!p) return;
      pending.delete(m.id);
      m.error ? p.reject(new Error(m.error.message || "error")) : p.resolve(m.result);
      return;
    }
    if (on[m.method]) on[m.method](m.params || {});
    if (m.id !== undefined) post({ jsonrpc: "2.0", id: m.id, result: {} });
  });

  /** The host's theme, colours and fonts, merged as it changes. */
  const context = {};
  function apply(ctx) {
    Object.assign(context, ctx || {});
    const root = document.documentElement;
    if (context.theme) root.dataset.theme = context.theme;
    const vars = (context.styles && context.styles.variables) || {};
    for (const [k, v] of Object.entries(vars)) if (v) root.style.setProperty(k, v);
    const fonts = context.styles && context.styles.css && context.styles.css.fonts;
    if (fonts && !document.getElementById("host-fonts")) {
      const s = document.createElement("style");
      s.id = "host-fonts";
      s.textContent = fonts;
      document.head.appendChild(s);
    }
  }
  const dark = () =>
    context.theme ? context.theme === "dark" : window.matchMedia("(prefers-color-scheme: dark)").matches;

  /**
   * Starts the card: `onInput` receives the tool's arguments, `onResult` its result, `onContext`
   * a change of theme.
   */
  async function start({ onInput, onResult, onContext }) {
    on["ui/notifications/tool-input"] = (p) => onInput && onInput(p.arguments || {});
    on["ui/notifications/tool-result"] = (r) => onResult(r.structuredContent || {}, r);
    on["ui/notifications/host-context-changed"] = (c) => {
      apply(c);
      if (onContext) onContext(c);
    };
    try {
      const init = await request("ui/initialize", {
        protocolVersion: "2026-01-26",
        appInfo: { name: "gedroots", version: "1" },
        appCapabilities: { availableDisplayModes: ["inline", "fullscreen"] },
      });
      apply(init && init.hostContext);
    } catch {}
    notify("ui/notifications/initialized", {});
    let last = 0;
    new ResizeObserver(() => {
      const h = Math.ceil(document.documentElement.getBoundingClientRect().height);
      if (h !== last) {
        last = h;
        notify("ui/notifications/size-changed", { width: document.documentElement.clientWidth, height: h });
      }
    }).observe(document.documentElement);
  }

  /** Calls one of GEDRoots' tools; its structured result. */
  async function call(name, args) {
    const r = await request("tools/call", { name, arguments: args });
    if (r && r.isError) throw new Error(((r.content || [])[0] || {}).text || "error");
    return (r && r.structuredContent) || {};
  }

  const el = (tag, cls, text) => {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text !== undefined) e.textContent = text;
    return e;
  };

  return { start, call, dark, el };
})();
