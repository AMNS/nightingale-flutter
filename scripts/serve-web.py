#!/usr/bin/env python3
"""Serve the app for browsers at http://localhost:8000, and have them ask each time whether files are new."""
import functools
import http.server
import pathlib


class Handler(http.server.SimpleHTTPRequestHandler):
    def end_headers(self):
        self.send_header("Cache-Control", "no-cache")
        super().end_headers()


folder = pathlib.Path(__file__).parent.parent / "nightingale/build/web"
serve = functools.partial(Handler, directory=str(folder))
print("http://localhost:8000")
http.server.ThreadingHTTPServer(("", 8000), serve).serve_forever()
