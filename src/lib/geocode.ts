// Offline place names: towns (GeoNames, CC BY 4.0) and countries, and matching typed
// text such as "Malatya", "Kadıköy, İstanbul" or a full address against them.

export type Town = { name: string; other: string[]; cc: string; region: string; lat: number; lon: number; pop: number };
export type Country = { cc: string; iso3: string; num: string; name: string; capital: string; other: string[] };
export type Match = {
  lat: number;
  lon: number;
  /** "Kadıköy, Istanbul, TR" */
  label: string;
  level: "town" | "country";
  score: number;
};
export type Gazetteer = {
  towns: Town[];
  /** Folded name of each town, for prefix search. */
  folded: string[];
  byName: Map<string, number[]>;
  countries: Country[];
  countryBy: Map<string, Country>;
  /** ISO number → [lat, lon] of the country's middle, filled in by the map. */
  middles: Map<string, [number, number]>;
};

/** Lower case, no accents, Turkish dotted/dotless i as plain i: "İstanbul" → "istanbul". */
export function fold(s: string): string {
  return s.replace(/İ/g, "i").replace(/ı/g, "i").toLowerCase().normalize("NFD").replace(/[̀-ͯ]/g, "")
    .replace(/[’'`´]/g, "").replace(/\s+/g, " ").trim();
}

export function buildGazetteer(placesTsv: string, countriesTsv: string): Gazetteer {
  const towns: Town[] = [];
  const folded: string[] = [];
  const byName = new Map<string, number[]>();
  const put = (k: string, i: number) => {
    if (!k) return;
    const a = byName.get(k);
    if (!a) byName.set(k, [i]);
    else if (a[a.length - 1] !== i) a.push(i);
  };
  for (const line of placesTsv.split("\n")) {
    if (!line || line[0] === "#") continue;
    const p = line.split("\t");
    const t: Town = { name: p[0], other: p[1] ? p[1].split("|") : [], cc: p[2], region: p[3], lat: +p[4], lon: +p[5], pop: +p[6] || 0 };
    const i = towns.push(t) - 1;
    const f = fold(t.name);
    folded.push(f);
    put(f, i);
    for (const o of t.other) put(fold(o), i);
  }
  const countries: Country[] = [];
  const countryBy = new Map<string, Country>();
  for (const line of countriesTsv.split("\n")) {
    if (!line || line[0] === "#") continue;
    const p = line.split("\t");
    const c: Country = { cc: p[0], iso3: p[1], num: p[2], name: p[3], capital: p[4], other: p[5] ? p[5].split("|") : [] };
    countries.push(c);
    for (const k of [c.name, ...c.other]) countryBy.set(fold(k), c);
    countryBy.set(c.cc.toLowerCase(), c);
    countryBy.set(c.iso3.toLowerCase(), c);
  }
  return { towns, folded, byName, countries, countryBy, middles: new Map() };
}

// Words in addresses that are never the place: "No", "Cd.", "Sk.", "Street"…
const NOISE = new Set(("no numara kat daire d cd cad cadde caddesi sk sok sokak sokagi mah mh mahalle mahallesi blv bulvar bulvari apt apartmani " +
  "site sitesi blok street st str road rd avenue ave lane ln drive dr boulevard blvd suite floor building po box the of").split(" "));

/** Short phrases in a text that might name a place, most specific (first) to least. */
function phrases(text: string): { f: string; part: number }[] {
  const out: { f: string; part: number }[] = [];
  const parts = text.split(/[,;\n/|()]+|\s[-–]\s/).map((x) => fold(x)).filter(Boolean);
  parts.forEach((part, pi) => {
    const words = part.replace(/[.:#"]/g, " ").split(" ").filter((w) => w && !/\d/.test(w));
    const skip = (w: string) => w.length < 3 || NOISE.has(w);
    if (words.length > 1 || (words.length === 1 && !skip(words[0]))) out.push({ f: words.join(" "), part: pi });
    for (let n = Math.min(3, words.length - 1); n >= 1; n--) {
      for (let i = 0; i + n <= words.length; i++) {
        const ws = words.slice(i, i + n);
        if (n === 1 && skip(ws[0])) continue;
        out.push({ f: ws.join(" "), part: pi });
      }
    }
  });
  return out;
}

const label = (t: Town) => [t.name, t.region && fold(t.region) !== fold(t.name) ? t.region : "", t.cc].filter(Boolean).join(", ");

/**
 * Places a text may mean, best first. A town named next to its region or country beats a
 * bigger town elsewhere: "Kadıköy, İstanbul" is the Istanbul district, not the village.
 * `hint.country` (an ISO code or name) and `hint.region` come from other fields.
 */
export function lookup(gz: Gazetteer, text: string, hint: { country?: string; region?: string } = {}): Match[] {
  const ph = phrases(text);
  if (!ph.length) return [];
  const inText = new Set(ph.map((p) => p.f));
  const hintCountry = hint.country ? gz.countryBy.get(fold(hint.country)) : undefined;
  const named = ph.map((p) => gz.countryBy.get(p.f)).filter((c): c is Country => !!c && !!c.name);
  const country = hintCountry ?? named[0];
  const regionHint = hint.region ? fold(hint.region) : "";
  const best = new Map<number, Match>();
  for (const p of ph) {
    // Two-letter codes are countries only when given as a hint, not inside text.
    for (const i of gz.byName.get(p.f) ?? []) {
      const t = gz.towns[i];
      const reg = fold(t.region);
      let score = Math.log10(t.pop + 10);
      if (reg && reg !== p.f && (inText.has(reg) || regionHint === reg || [...inText].some((x) => x.length > 3 && reg.startsWith(x + " ")))) score += 6;
      if (country) score += country.cc === t.cc ? 4 : -4;
      score += p.f.split(" ").length - 1; // longer names are surer
      score -= p.part * 0.1; // earlier parts of an address are more specific
      const prev = best.get(i);
      if (!prev || prev.score < score) best.set(i, { lat: t.lat, lon: t.lon, label: label(t), level: "town", score });
    }
  }
  const out = [...best.values()].sort((a, b) => b.score - a.score);
  if (country && gz.middles.has(country.num) && (!out.length || ph.every((p) => gz.countryBy.get(p.f) || !gz.byName.has(p.f)))) {
    const [lat, lon] = gz.middles.get(country.num)!;
    out.push({ lat, lon, label: country.name, level: "country", score: 1 });
    if (out.length === 1 || out[0].level === "country") return out.sort((a, b) => b.score - a.score);
  }
  return out;
}

/** For the search box: towns whose name starts with what was typed, biggest first. */
export function suggest(gz: Gazetteer, q: string, limit = 8): Match[] {
  const f = fold(q);
  if (f.length < 2) return [];
  const exact = lookup(gz, q).slice(0, 3);
  const out: Match[] = [...exact];
  const have = new Set(out.map((m) => `${m.lat},${m.lon}`));
  for (let i = 0; i < gz.towns.length && out.length < limit; i++) {
    if (!gz.folded[i].startsWith(f)) continue;
    const t = gz.towns[i];
    const k = `${t.lat},${t.lon}`;
    if (have.has(k)) continue;
    have.add(k);
    out.push({ lat: t.lat, lon: t.lon, label: label(t), level: "town", score: 0 });
  }
  return out;
}

let loading: Promise<Gazetteer> | null = null;
/** The bundled lists, loaded on first use (about 6 MB of text). */
export function loadGazetteer(): Promise<Gazetteer> {
  loading ??= Promise.all([import("../data/places.tsv?raw"), import("../data/countries.tsv?raw")]).then(([p, c]) =>
    buildGazetteer(p.default, c.default),
  );
  return loading;
}
