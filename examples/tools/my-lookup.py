#!/usr/bin/env python3
"""Example tool for Mnemosyne: print JSON with nodes and links, nothing else.

Types: Domain Host IP Netblock ASN URL Email Username Account Person
Organisation Phone Wallet Hash Location Document Other
"""
import json
import sys

value = sys.argv[1]
kind = "Email" if "@" in value else "Domain"
domain = value.split("@")[-1]

out = {
    "nodes": [
        {"type": kind, "value": value},
        {"type": "URL", "value": f"https://{domain}/", "attrs": {"note": "made by my-lookup.py"}},
    ],
    "links": [
        {"from": f"{kind}|{value}", "to": f"URL|https://{domain}/", "label": "website"},
    ],
}
print(json.dumps(out))
