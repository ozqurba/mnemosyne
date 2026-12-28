// Where a node is, from its fields or its value. Plain functions, tested with node:test.

import type { Entity } from "./api";
// .ts: the tests run this file in Node, which needs the full name.
import { fold, lookup, type Gazetteer } from "./geocode.ts";

export type Place = { lat: number; lon: number };

const ok = (lat: number, lon: number) =>
  Number.isFinite(lat) && Number.isFinite(lon) && Math.abs(lat) <= 90 && Math.abs(lon) <= 180 && !(lat === 0 && lon === 0);

/** "41.0082, 28.9784", "41.0082 28.9784", "41.0082;28.9784" or "41.0082° N, 28.9784° E". */
export function parsePlace(text: string): Place | null {
  const m = (text || "").trim().match(
    /^(-?\d{1,2}(?:\.\d+)?)\s*°?\s*([NS])?\s*[,; ]\s*(-?\d{1,3}(?:\.\d+)?)\s*°?\s*([EW])?$/i,
  );
  if (!m) return null;
  let lat = Number(m[1]), lon = Number(m[3]);
  if (m[2]?.toUpperCase() === "S") lat = -Math.abs(lat);
  if (m[4]?.toUpperCase() === "W") lon = -Math.abs(lon);
  return ok(lat, lon) ? { lat, lon } : null;
}

const LAT = ["lat", "latitude"];
const LON = ["lon", "lng", "long", "longitude"];
const PAIR = ["coordinates", "coords", "gps", "loc", "location", "position"];

/** Fields first (lat + lon, or one "coordinates" field), then a Location node's own value. */
export function placeOf(e: Entity): Place | null {
  const a: Record<string, string> = {};
  for (const [k, v] of Object.entries(e.attrs ?? {})) a[k.toLowerCase().trim()] = String(v);
  const la = LAT.find((k) => a[k] != null), lo = LON.find((k) => a[k] != null);
  if (la && lo) {
    const lat = parseFloat(a[la]), lon = parseFloat(a[lo]);
    if (ok(lat, lon)) return { lat, lon };
  }
  for (const k of PAIR) if (a[k] != null) { const p = parsePlace(a[k]); if (p) return p; }
  if (e.type === "Location") return parsePlace(e.value);
  return null;
}

/**
 * Rings that cross the 180° line (Russia, Fiji) jump from +180 to -180 and would be drawn
 * as a stripe across the whole map: move their western half past +180 instead.
 * Antarctica, which wraps the pole, is left as it is.
 */
export function unwrapRing(ring: number[][]): number[][] {
  let jumps = false, south = 0;
  for (let i = 0; i < ring.length; i++) {
    south = Math.min(south, ring[i][1]);
    if (i && Math.abs(ring[i][0] - ring[i - 1][0]) > 180) jumps = true;
  }
  if (!jumps || south < -60) return ring;
  return ring.map(([x, y]) => [x < 0 ? x + 360 : x, y]);
}

/** unwrapRing on every ring of a GeoJSON Polygon or MultiPolygon geometry, in place. */
export function unwrapGeometry(g: { type: string; coordinates?: any }) {
  if (g.type === "Polygon") g.coordinates = g.coordinates.map(unwrapRing);
  else if (g.type === "MultiPolygon") g.coordinates = g.coordinates.map((p: number[][][]) => p.map(unwrapRing));
  else if (g.type === "MultiLineString") g.coordinates = g.coordinates.map(unwrapRing);
  else if (g.type === "LineString") g.coordinates = unwrapRing(g.coordinates);
}


export type Found = Place & {
  /** Set when the place comes from a name: "Kadıköy, Istanbul, TR". */
  approx?: string;
  level?: "town" | "country";
};

const ADDRESS = ["address", "adres", "street address", "location", "konum", "place"];
const CITY = ["city", "town", "şehir", "sehir", "il", "ilçe", "ilce", "district"];
const REGION = ["region", "state", "province", "il", "county"];
const COUNTRY = ["country", "ülke", "ulke", "country code", "countrycode"];

/**
 * Where a node is: exact coordinates first (placeOf), else a name matched against the
 * bundled place list: a Location node's value, an address field, or city (+ region, country)
 * fields. A country alone (whois "country: US") counts only when `countries` is on.
 */
export function findPlace(e: Entity, gz: Gazetteer | null, opts: { countries: boolean } = { countries: false }): Found | null {
  const exact = placeOf(e);
  if (exact || !gz) return exact;
  const a: Record<string, string> = {};
  for (const [k, v] of Object.entries(e.attrs ?? {})) a[k.toLowerCase().trim()] = String(v).trim();
  const pick = (keys: string[]) => keys.map((k) => a[k]).find((v) => v);
  const country = pick(COUNTRY);
  const region = pick(REGION);
  const tries: string[] = [];
  if (e.type === "Location") tries.push(e.value, e.label);
  const addr = pick(ADDRESS);
  if (addr) tries.push(addr);
  const city = pick(CITY);
  if (city) tries.push(city);
  for (const t of tries) {
    if (!t) continue;
    const m = lookup(gz, t, { country, region })[0];
    if (m && (m.level === "town" || opts.countries || e.type === "Location")) return { lat: m.lat, lon: m.lon, approx: m.label, level: m.level };
  }
  if (opts.countries && country) {
    const c = gz.countryBy.get(fold(country));
    const mid = c && gz.middles.get(c.num);
    if (c && mid) return { lat: mid[0], lon: mid[1], approx: c.name, level: "country" };
  }
  return null;
}
