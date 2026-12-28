#!/usr/bin/env bash
# Pack the Firefox extension for signing on addons.mozilla.org ("On your own", unlisted).
#   scripts/firefox-package.sh [out-dir]   → mnemosyne-firefox-<version>.zip
set -euo pipefail
cd "$(dirname "$0")/../extension"
out="${1:-..}"
ver=$(python3 -c 'import json; print(json.load(open("manifest.firefox.json"))["version"])')
zip="$(cd "$out" && pwd)/mnemosyne-firefox-$ver.zip"
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
cp popup.html popup.css popup.js reader.js "$tmp/"
mkdir "$tmp/icons" && cp icons/32.png icons/128.png "$tmp/icons/"
cp manifest.firefox.json "$tmp/manifest.json"
rm -f "$zip"
(cd "$tmp" && python3 -c 'import sys, zipfile, os
z = zipfile.ZipFile(sys.argv[1], "w", zipfile.ZIP_DEFLATED)
for root, _, files in os.walk("."):
    for f in sorted(files):
        p = os.path.join(root, f)[2:]
        z.write(p, p)
z.close()' "$zip")
echo "$zip"
