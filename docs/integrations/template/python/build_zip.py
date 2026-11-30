#!/usr/bin/env python3
"""Packs echo.py and its manifest into echo-linux-x86_64.zip and prints the
zip's sha256, for the release's copy of aflos-integration.toml."""
import hashlib, os, zipfile

here = os.path.dirname(os.path.abspath(__file__))
out = os.path.join(here, "echo-linux-x86_64.zip")
with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
    z.write(os.path.join(here, "aflos-integration.toml"), "aflos-integration.toml")
    info = zipfile.ZipInfo("echo.py")
    info.external_attr = 0o755 << 16  # runnable once Aflos unpacks it
    info.compress_type = zipfile.ZIP_DEFLATED
    z.writestr(info, open(os.path.join(here, "echo.py"), "rb").read())
print(out)
print("sha256", hashlib.sha256(open(out, "rb").read()).hexdigest())
