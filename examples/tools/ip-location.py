#!/usr/bin/env python3
"""Mnemosyne tool: rough location of an IP address from ipinfo.io.

Prints Mnemosyne JSON: the IP with lat, lon, city, region, country and org fields.
Set IPINFO_TOKEN for more than the free daily lookups.
"""
import json
import os
import sys
import urllib.request

ip = sys.argv[1].strip()
url = f"https://ipinfo.io/{ip}/json"
req = urllib.request.Request(url, headers={"Accept": "application/json", "User-Agent": "mnemosyne-tool"})
token = os.environ.get("IPINFO_TOKEN")
if token:
    req.add_header("Authorization", f"Bearer {token}")
with urllib.request.urlopen(req, timeout=30) as r:
    info = json.load(r)

if info.get("bogon"):
    sys.exit(f"{ip} is a private or reserved address: it has no public location")

attrs = {k: str(info[k]) for k in ("city", "region", "country", "org", "timezone") if info.get(k)}
if "," in info.get("loc", ""):
    attrs["lat"], attrs["lon"] = (s.strip() for s in info["loc"].split(",", 1))
attrs["location source"] = "ipinfo.io (approximate)"
print(json.dumps({"nodes": [{"type": "IP", "value": ip, "attrs": attrs}], "links": []}))
