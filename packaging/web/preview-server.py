#!/usr/bin/env python3
"""Static preview server for the FilmCraft sandbox deployment.

Serves, on :3000 (the port the public preview URL reaches through Caddy):
  /                     the editor page (the same full-viewport <iframe> embed the Next.js
                        scaffold's src/app/page.tsx renders; the heavy Next dev server
                        does not survive this 4 GiB sandbox, so this is the static twin)
  /filmcraft/*         the web distribution from public/filmcraft (cargo xtask web output,
                        deployed by packaging/web/deploy-preview.sh)
  /wasm-module         the WASM module alias: Brotli (q11, 16 MiB window) precompressed
                        bytes with Content-Encoding: br when the client accepts it, the
                        raw module otherwise -- the static twin of the scaffold's
                        src/app/wasm-module/route.ts handler.

Everything else answers 404 with a short note. Usage: preview-server.py [PORT] [ROOT]
(ROOT defaults to the scaffold checkout that contains public/filmcraft).
"""
import os
import sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import urlparse, unquote

PORT = int(sys.argv[1]) if len(sys.argv) > 1 else 3000
ROOT = sys.argv[2] if len(sys.argv) > 2 else "/home/z/my-project"
FC = os.path.join(ROOT, "public", "filmcraft")

INDEX_HTML = """<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>FilmCraft video editor</title>
<style>html,body{margin:0;padding:0;height:100%;background:#101318;overflow:hidden}</style>
</head>
<body>
<!-- The FilmCraft web build, embedded full-viewport the way its hosting documentation
     prescribes (packaging/web/README.md, "Embedding in a page (iframe)"). Keyboard
     shortcuts reach the editor after a click into it. -->
<iframe src="/filmcraft/index.html" title="FilmCraft video editor"
        style="position:fixed;inset:0;width:100vw;height:100vh;border:0"
        allow="fullscreen; clipboard-read; clipboard-write" allowFullScreen></iframe>
</body>
</html>
"""

MIME = {
    ".wasm": "application/wasm",
    ".js": "text/javascript; charset=utf-8",
    ".html": "text/html; charset=utf-8",
    ".css": "text/css; charset=utf-8",
    ".png": "image/png",
    ".svg": "image/svg+xml",
    ".ico": "image/x-icon",
    ".json": "application/json",
    ".md": "text/markdown; charset=utf-8",
    ".br": "application/octet-stream",
}


def content_type(path: str) -> str:
    return MIME.get(os.path.splitext(path)[1].lower(), "application/octet-stream")


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    server_version = "filmcraft-preview/1.0"

    def log_message(self, fmt, *args):
        sys.stderr.write("%s %s\n" % (self.address_string(), fmt % args))

    def _not_found(self):
        body = (
            "<!DOCTYPE html><meta charset='utf-8'><title>404</title>"
            "<body style='font-family:sans-serif;background:#101318;color:#9aa4b2;"
            "display:flex;align-items:center;justify-content:center;height:100vh'>"
            "<p>The preview serves the FilmCraft editor at <a style='color:#6ea8fe' href='/'>/</a>.</p>"
            "</body>"
        ).encode()
        self.send_response(404)
        self.send_header("Content-Type", "text/html; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def _file(self, path: str, extra_headers=()):
        try:
            with open(path, "rb") as fh:
                data = fh.read()
        except OSError:
            self._not_found()
            return
        self.send_response(200)
        self.send_header("Content-Type", content_type(path))
        self.send_header("Content-Length", str(len(data)))
        for k, v in extra_headers:
            self.send_header(k, v)
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        url = urlparse(self.path)
        path = unquote(url.path)

        if path in ("/", "/index.html"):
            body = INDEX_HTML.encode()
            self.send_response(200)
            self.send_header("Content-Type", "text/html; charset=utf-8")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
            return

        if path == "/wasm-module":
            raw = os.path.join(FC, "filmcraft_web_bg.wasm")
            br = raw + ".br"
            if "br" in (self.headers.get("Accept-Encoding") or "") and os.path.exists(br):
                # Content-Length is the compressed size: the client decodes the transfer.
                self._file(br, [("Content-Encoding", "br"), ("Vary", "Accept-Encoding"),
                                ("Cache-Control", "public, max-age=31536000, immutable")])
            else:
                self._file(raw, [("Vary", "Accept-Encoding"),
                                 ("Cache-Control", "public, max-age=31536000, immutable")])
            return

        if path.startswith("/filmcraft") or path.startswith("/favicon"):
            # /filmcraft, /filmcraft/ -> the document; /filmcraft/<asset> -> the file.
            rel = path[len("/filmcraft"):].lstrip("/")
            if rel in ("", "index.html"):
                self._file(os.path.join(FC, "index.html"))
                return
            target = os.path.realpath(os.path.join(FC, rel))
            if not target.startswith(os.path.realpath(FC) + os.sep) or not os.path.isfile(target):
                self._not_found()
                return
            self._file(target)
            return

        self._not_found()


def main():
    httpd = ThreadingHTTPServer(("0.0.0.0", PORT), Handler)
    sys.stderr.write(f"preview server on :{PORT}, root {ROOT}\n")
    httpd.serve_forever()


if __name__ == "__main__":
    main()
