"""Serve a directory over http on a free localhost port and write the port to a file.

    python3 serve_release.py DIR PORT_FILE

Stands in for GitHub in the installer tests: DIR holds releases.json and
download/<tag>/<file>.
"""

import http.server
import os
import sys

os.chdir(sys.argv[1])
server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), http.server.SimpleHTTPRequestHandler)
with open(sys.argv[2], "w", encoding="utf-8") as f:
    f.write(str(server.server_address[1]))
server.serve_forever()
