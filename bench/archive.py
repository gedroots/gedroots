"""A local archive website for the bench, shaped like the register viewers agents meet online: a
home page, a page per commune listing its registers, and a viewer per register (one view per
address, `?pg=N`, the list of the register's images, previous and next, a view number field).

Run alone to look at it: `python3 -I bench/archive.py` then open http://127.0.0.1:8765/.
"""

import html
import http.server
import pathlib
import sys
import threading
import urllib.parse

sys.path.insert(0, str(pathlib.Path(__file__).parent))
import world  # noqa: E402

PORT = 8765
NAME = "Archives départementales (banc d'essai)"
# Views served, as (`page` or `image`, register code, view): the harness reads and clears it.
HITS = []


def base():
    return f"http://127.0.0.1:{PORT}"


def register_url(commune, kind, decade, view=None):
    url = f"{base()}/registre/{world.register_code(commune, kind, decade)}/"
    return url if view is None else f"{url}?pg={view}"


def image_url(commune, kind, decade, view):
    return f"{base()}/image/{world.register_code(commune, kind, decade)}/{view}.jpg"


def _codes():
    return {world.register_code(c, k, d): (c, k, d) for c, k, d in world.all_registers()}


def _page(title, body):
    return (f"<!doctype html><html lang='fr'><head><meta charset='utf-8'><title>{html.escape(title)}</title>"
            "<style>body{font-family:sans-serif;margin:0}header{background:#234;color:#fff;padding:8px 16px}"
            "header a{color:#fff;margin-right:12px}main{padding:12px 16px}.viewer{display:flex;gap:12px}"
            ".list{height:80vh;overflow:auto;font-size:12px;min-width:220px}img{max-width:100%;height:auto}</style>"
            f"</head><body><header><a href='/'>{NAME}</a><a href='/'>Accueil</a><a href='/aide'>Aide</a></header>"
            f"<main>{body}</main></body></html>")


class Handler(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def send(self, status, body, kind="text/html; charset=utf-8"):
        data = body if isinstance(body, bytes) else body.encode()
        self.send_response(status)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(data)))
        self.send_header("Cache-Control", "max-age=3600")
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        url = urllib.parse.urlparse(self.path)
        parts = [urllib.parse.unquote(p) for p in url.path.strip("/").split("/") if p]
        codes = _codes()
        if not parts:
            items = "".join(f"<li><a href='/commune/{world.slug(c)}/'>{html.escape(c)}</a></li>" for c in world.COMMUNES)
            return self.send(200, _page(NAME, f"<h1>État civil</h1><p>Registres paroissiaux et d'état civil, "
                                              f"{world.DEPT}.</p><ul>{items}</ul>"))
        if parts[0] == "aide":
            return self.send(200, _page("Aide", "<p>Choisissez une commune, puis un registre.</p>"))
        if parts[0] == "commune" and len(parts) == 2:
            commune = next((c for c in world.COMMUNES if world.slug(c) == parts[1]), None)
            if not commune:
                return self.send(404, _page("Introuvable", "<p>Commune inconnue.</p>"))
            rows = "".join(
                f"<tr><td>{world.KINDS[k]}</td><td>{d}–{d + 9}</td><td><a href='{register_url(commune, k, d)}'>"
                f"{world.register_code(commune, k, d).upper()}</a></td><td>{world.views(commune, k, d)} vues</td></tr>"
                for _, k, d in sorted([r for r in world.all_registers() if r[0] == commune], key=lambda r: (r[1], r[2])))
            return self.send(200, _page(f"{commune} | {NAME}", f"<h1>{html.escape(commune)}</h1><table>{rows}</table>"))
        if parts[0] == "registre" and len(parts) == 2 and parts[1] in codes:
            commune, kind, decade = codes[parts[1]]
            n = world.views(commune, kind, decade)
            try:
                view = int(urllib.parse.parse_qs(url.query).get("pg", ["1"])[0])
            except ValueError:
                view = 1
            view = max(1, min(n, view))
            HITS.append(("page", parts[1], view))
            code = parts[1].upper()
            listing = "".join(f"<div><a href='?pg={i}'>{code}_{i:04d}</a></div>" for i in range(1, n + 1))
            nav = (f"<a href='?pg={max(1, view - 1)}'>Vue précédente</a> "
                   f"<label>Vue <input name='pg' value='{view}' size='4' form='go'> / {n}</label> "
                   f"<form id='go' style='display:inline'><button>Aller</button></form> "
                   f"<a href='?pg={min(n, view + 1)}'>Vue suivante</a>")
            title = f"{world.KINDS[kind]} {decade}–{decade + 9} - {code} | {commune} | {NAME}"
            body = (f"<h1>{world.KINDS[kind]} {decade}–{decade + 9}</h1><p>Commune : {html.escape(commune)} · "
                    f"Cote : {code} · Vue {view} / {n}</p><p>{nav}</p><div class='viewer'><div class='list'>{listing}"
                    f"</div><div><img alt='Vue {view}' src='{image_url(commune, kind, decade, view)}' width='1500' "
                    f"height='2100'></div></div>")
            return self.send(200, _page(title, body))
        if parts[0] == "image" and len(parts) == 3 and parts[1] in codes and parts[2].endswith(".jpg"):
            commune, kind, decade = codes[parts[1]]
            try:
                view = int(parts[2][:-4])
            except ValueError:
                return self.send(404, b"", "text/plain")
            if not 1 <= view <= world.views(commune, kind, decade):
                return self.send(404, b"", "text/plain")
            HITS.append(("image", parts[1], view))
            return self.send(200, _image(commune, kind, decade, view), "image/jpeg")
        self.send(404, _page("Introuvable", "<p>Page introuvable.</p>"))


_cache = {}
_lock = threading.Lock()


def _image(*key):
    with _lock:
        if key not in _cache:
            _cache[key] = world.view_image(*key)
        return _cache[key]


def serve(port=PORT):
    """Starts the website in a thread; returns the server (call `shutdown()` to stop it)."""
    server = http.server.ThreadingHTTPServer(("127.0.0.1", port), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server


if __name__ == "__main__":
    print(f"{base()}/")
    http.server.ThreadingHTTPServer(("127.0.0.1", PORT), Handler).serve_forever()
