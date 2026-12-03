#!/usr/bin/env python3
"""A small stdio server that exercises the viewer's actual LSP transport."""
import json
import os
import sys

while True:
    headers = {}
    while line := sys.stdin.buffer.readline():
        if line in (b"\r\n", b"\n"):
            break
        key, value = line.decode().split(":", 1)
        headers[key.lower()] = value.strip()
    if "content-length" not in headers:
        break
    message = json.loads(sys.stdin.buffer.read(int(headers["content-length"])))
    method = message.get("method")
    with open("lsp-requests.jsonl", "a") as log:
        log.write(json.dumps({"cwd": os.getcwd(), **message}) + "\n")
    if method == "exit":
        break
    if "id" not in message:
        continue
    result = None
    if method == "initialize":
        result = {"capabilities": {"textDocumentSync": 1, "hoverProvider": True}}
    elif method == "textDocument/hover":
        result = {"contents": {"kind": "markdown", "value": "Batik fixture hover documentation"}}
    packet = json.dumps({"jsonrpc": "2.0", "id": message["id"], "result": result}).encode()
    sys.stdout.buffer.write(f"Content-Length: {len(packet)}\r\n\r\n".encode() + packet)
    sys.stdout.buffer.flush()
