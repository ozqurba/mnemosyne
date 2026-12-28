#!/usr/bin/env python3
"""Build the offline place lists in src/data/ from GeoNames dumps.

Download from https://download.geonames.org/export/dump/ into one folder:
  cities5000.zip (unzipped: cities5000.txt), countryInfo.txt, admin1CodesASCII.txt
then:  python3 scripts/make-places.py <that folder>
Country dumps in the same folder (e.g. TR.txt from TR.zip) add that country's districts
(ADM2), quarters (PPLX) and every village and town (PPL*), whatever their size.

GeoNames data is CC BY 4.0 (https://www.geonames.org). The output keeps, per town of
5000 people or more: name, other spellings, country, region, coordinates and population.
"""
import os
import sys
import unicodedata

src = sys.argv[1]
out = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "src", "data")


def fold(s):
    s = s.replace("İ", "i").replace("ı", "i").lower()
    return "".join(c for c in unicodedata.normalize("NFD", s) if unicodedata.category(c) != "Mn")


def latin(s):
    return all(c.isascii() or "LATIN" in unicodedata.name(c, "") for c in s if c.isalpha())


regions = {}
with open(os.path.join(src, "admin1CodesASCII.txt"), encoding="utf-8") as f:
    for line in f:
        p = line.rstrip("\n").split("\t")
        if len(p) >= 2:
            regions[p[0]] = p[1]

rows = []
ids = set()


# "Doğanşehir İlçesi" → "Doğanşehir": districts carry the word for district.
SUFFIXES = (" İlçesi", " Ilcesi", " District", " Merkez")


def add(p):
    gid, name, ascii_, alts, lat, lon, cc, a1, pop = p[0], p[1], p[2], p[3], p[4], p[5], p[8], p[10], int(p[14] or 0)
    for suf in SUFFIXES:
        if name.endswith(suf):
            name = name[: -len(suf)]
            ascii_ = ascii_[: -len(suf)] if ascii_.lower().endswith(fold(suf)) else ascii_
    if gid in ids:
        return
    ids.add(gid)
    seen = {fold(name)}
    other = []
    for a in [ascii_] + (alts.split(",") if pop >= 50000 else []):
        a = a.strip()
        # Skip airport and other short codes ("MLX", "SHA").
        if not a or len(a) > 30 or not latin(a) or (a.isupper() and len(a) <= 4) or fold(a) in seen or len(other) >= 3:
            continue
        seen.add(fold(a))
        other.append(a)
    rows.append((pop, name, "|".join(other), cc, regions.get(f"{cc}.{a1}", ""), f"{float(lat):.4f}", f"{float(lon):.4f}"))


with open(os.path.join(src, "cities5000.txt"), encoding="utf-8") as f:
    for line in f:
        add(line.rstrip("\n").split("\t"))

for fn in sorted(os.listdir(src)):
    if len(fn) == 6 and fn.endswith(".txt") and fn[:2].isupper():
        with open(os.path.join(src, fn), encoding="utf-8") as f:
            for line in f:
                p = line.rstrip("\n").split("\t")
                if p[7] == "ADM2" or p[7].startswith("PPL") and p[7] not in ("PPLH", "PPLQ", "PPLW", "PPLCH"):
                    add(p)
# A district and its centre town (or a town listed twice) are one place: same name, same
# region, closer than about 15 km. Keep the one with more people.
rows.sort(key=lambda r: -r[0])
kept, near = [], {}
for r in rows:
    key = (fold(r[1]), r[3], r[4])
    lat, lon = float(r[5]), float(r[6])
    if any(abs(lat - a) < 0.15 and abs(lon - b) < 0.15 for a, b in near.get(key, [])):
        continue
    near.setdefault(key, []).append((lat, lon))
    kept.append(r)
rows = kept
with open(os.path.join(out, "places.tsv"), "w", encoding="utf-8") as f:
    f.write("# Towns of 5000+ people. GeoNames, CC BY 4.0. name, other names, country, region, lat, lon, population\n")
    for pop, name, other, cc, reg, lat, lon in rows:
        f.write(f"{name}\t{other}\t{cc}\t{reg}\t{lat}\t{lon}\t{pop}\n")

# Extra names people type, Turkish included.
ALIASES = {
    "TR": "Türkiye|Turkiye|Türkei", "US": "USA|United States of America|America|Amerika|ABD", "GB": "UK|Britain|Great Britain|England|İngiltere",
    "RU": "Russia|Rusya", "DE": "Germany|Almanya", "FR": "Fransa", "GR": "Yunanistan", "SY": "Suriye", "IR": "İran", "IQ": "Irak",
    "NL": "Holland|Hollanda", "AE": "UAE|BAE", "KR": "South Korea|Güney Kore", "KP": "North Korea|Kuzey Kore", "CZ": "Czechia",
    "CN": "Çin", "JP": "Japonya", "IT": "İtalya", "ES": "İspanya", "AZ": "Azerbaycan", "GE": "Gürcistan", "BG": "Bulgaristan",
    "UA": "Ukrayna", "CY": "Kıbrıs", "EG": "Mısır", "SA": "Suudi Arabistan", "IN": "Hindistan", "AT": "Avusturya", "CH": "İsviçre",
    "SE": "İsveç", "NO": "Norveç", "BE": "Belçika", "PL": "Polonya", "BR": "Brezilya", "CA": "Kanada",
}
with open(os.path.join(src, "countryInfo.txt"), encoding="utf-8") as f, open(os.path.join(out, "countries.tsv"), "w", encoding="utf-8") as o:
    o.write("# GeoNames, CC BY 4.0. ISO code, ISO3, ISO number, name, capital, other names\n")
    for line in f:
        if line.startswith("#"):
            continue
        p = line.rstrip("\n").split("\t")
        o.write(f"{p[0]}\t{p[1]}\t{p[2]}\t{p[4]}\t{p[5]}\t{ALIASES.get(p[0], '')}\n")
print(len(rows), "places")
